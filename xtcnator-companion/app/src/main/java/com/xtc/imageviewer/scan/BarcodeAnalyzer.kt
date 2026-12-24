package com.xtc.imageviewer.scan

import android.os.SystemClock
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage

/**
 * CameraX analyzer feeding frames to the bundled on-device ML Kit
 * barcode scanner, restricted to DATA_MATRIX. Per frame it reports
 * every detection (for the debug overlay) and, when a valid
 * BBBBBBIIII payload is among them, the center-most valid code.
 */
class BarcodeAnalyzer(
    private val onDetections: (
        detections: List<CodeDetection>,
        frameWidth: Int,
        frameHeight: Int,
        latencyMs: Long,
    ) -> Unit,
    private val onCode: (payload: ScannedPayload, latencyMs: Long) -> Unit,
) : ImageAnalysis.Analyzer {

    private val scanner = BarcodeScanning.getClient(
        BarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_DATA_MATRIX)
            .build()
    )

    /** Set false while the viewer is open so frames stop being read. */
    @Volatile
    var paused: Boolean = false

    override fun analyze(imageProxy: ImageProxy) {
        val started = SystemClock.elapsedRealtime()
        val mediaImage = imageProxy.image
        if (paused || mediaImage == null) {
            imageProxy.close()
            return
        }
        val input = InputImage.fromMediaImage(mediaImage, imageProxy.imageInfo.rotationDegrees)
        scanner.process(input)
            .addOnSuccessListener { barcodes ->
                val detections = barcodes.mapNotNull { barcode ->
                    val raw = barcode.rawValue ?: return@mapNotNull null
                    val box = barcode.boundingBox ?: return@mapNotNull null
                    CodeDetection(
                        payload = raw,
                        centerX = box.exactCenterX(),
                        centerY = box.exactCenterY(),
                        area = (box.width().toFloat() * box.height().toFloat()),
                    )
                }
                val latency = SystemClock.elapsedRealtime() - started
                onDetections(detections, imageProxy.width, imageProxy.height, latency)
                val best = CodeSelector.selectClosestToCenter(
                    detections.filter { PayloadParser.parse(it.payload) != null },
                    frameCenterX = imageProxy.width / 2f,
                    frameCenterY = imageProxy.height / 2f,
                )
                if (best != null) {
                    PayloadParser.parse(best.payload)?.let { parsed ->
                        onCode(parsed, latency)
                    }
                }
            }
            .addOnCompleteListener { imageProxy.close() }
            .addOnFailureListener { imageProxy.close() }
    }
}
