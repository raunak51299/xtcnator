package com.xtc.imageviewer.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import android.util.Size
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size as UiSize
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.xtc.imageviewer.data.IndexedBook
import com.xtc.imageviewer.data.LibraryIndexLogic
import com.xtc.imageviewer.data.ScanResolution
import com.xtc.imageviewer.scan.BarcodeAnalyzer
import com.xtc.imageviewer.scan.CodeDetection
import com.xtc.imageviewer.scan.ScannedPayload
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.hypot

private data class PendingChoice(val raw: String, val imageId: Int, val books: List<IndexedBook>)

internal fun clampZoomRatio(value: Float, min: Float, max: Float): Float =
    value.coerceIn(min.coerceAtLeast(0.1f), max.coerceAtLeast(min))

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScannerScreen(
    state: XtcAppState,
    onOpenLibrary: () -> Unit,
    onPickFolder: () -> Unit,
    onOpenImage: (IndexedBook, Int) -> Unit,
    onReindex: () -> Unit,
) {
    val context = LocalContext.current
    val view = LocalView.current
    val lifecycleOwner = LocalLifecycleOwner.current

    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED
        )
    }
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted -> hasPermission = granted }
    LaunchedEffect(Unit) {
        if (!hasPermission) permissionLauncher.launch(Manifest.permission.CAMERA)
    }

    var camera by remember { mutableStateOf<Camera?>(null) }
    var zoomStateValue by remember { mutableStateOf<androidx.camera.core.ZoomState?>(null) }
    var zoomRatio by remember { mutableFloatStateOf(1.8f) }
    var initialZoomApplied by remember { mutableStateOf(false) }
    LaunchedEffect(camera) { initialZoomApplied = false }
    DisposableEffect(camera) {
        val info = camera?.cameraInfo
        val observer = androidx.lifecycle.Observer<androidx.camera.core.ZoomState> { zs ->
            zoomStateValue = zs
            // Apply the tuned 1.8x scan zoom only once the camera
            // reports a real zoom range (value is often null/1x right
            // after bindToLifecycle, which used to clamp us to 1.0x).
            if (!initialZoomApplied && zs.maxZoomRatio > 1f) {
                initialZoomApplied = true
                val target = clampZoomRatio(1.8f, zs.minZoomRatio, zs.maxZoomRatio)
                zoomRatio = target
                camera?.cameraControl?.setZoomRatio(target)
            }
        }
        info?.zoomState?.observe(lifecycleOwner, observer)
        onDispose { info?.zoomState?.removeObserver(observer) }
    }
    val zoomState = zoomStateValue
    var torchEnabled by remember { mutableStateOf(false) }
    var showDebugSheet by remember { mutableStateOf(false) }
    var debugOverlay by remember { mutableStateOf(false) }
    var lastPayload by remember { mutableStateOf<String?>(null) }
    var lastLatencyMs by remember { mutableLongStateOf(0L) }
    var lastDetections by remember { mutableStateOf<List<CodeDetection>>(emptyList()) }
    var frameWidth by remember { mutableIntStateOf(0) }
    var frameHeight by remember { mutableIntStateOf(0) }
    var scanProblem by remember { mutableStateOf<String?>(null) }
    var lastProblemShownAt by remember { mutableLongStateOf(0L) }
    var choice by remember { mutableStateOf<PendingChoice?>(null) }
    var dismissedChoice by remember { mutableStateOf<Pair<String, Long>?>(null) }

    fun setZoom(value: Float) {
        val zs = zoomState
        val clamped = clampZoomRatio(value, zs?.minZoomRatio ?: 1f, zs?.maxZoomRatio ?: 1f)
        zoomRatio = clamped
        camera?.cameraControl?.setZoomRatio(clamped)
    }

    fun fireHaptic() {
        val constant = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            HapticFeedbackConstants.CONFIRM
        } else {
            @Suppress("DEPRECATION")
            HapticFeedbackConstants.CLOCK_TICK
        }
        view.performHapticFeedback(constant)
    }

    fun showProblem(message: String) {
        val now = SystemClock.uptimeMillis()
        if (now - lastProblemShownAt >= 2_000L) {
            lastProblemShownAt = now
            scanProblem = message
        }
    }

    val analyzer = remember {
        BarcodeAnalyzer(
            onDetections = { detections, w, h, latency ->
                lastDetections = detections
                frameWidth = w
                frameHeight = h
                lastLatencyMs = latency
            },
            onCode = { parsed: ScannedPayload, latency ->
                lastPayload = parsed.raw
                lastLatencyMs = latency
                val dismissed = dismissedChoice?.let { (raw, at) ->
                    raw == parsed.raw && SystemClock.uptimeMillis() - at < 5_000L
                } == true
                if (choice == null && !dismissed) {
                    val found = LibraryIndexLogic.resolveScan(
                        state.books, parsed.bookId, parsed.imageId
                    )
                    when (found) {
                        is ScanResolution.Open -> if (!state.inCooldown(parsed.raw)) {
                            fireHaptic()
                            onOpenImage(found.book, parsed.imageId)
                        }
                        is ScanResolution.Choose -> if (!state.inCooldown(parsed.raw)) {
                            fireHaptic()
                            choice = PendingChoice(parsed.raw, parsed.imageId, found.books)
                        }
                        is ScanResolution.MissingImage -> showProblem(
                            "IMG ${parsed.imageId} not in " +
                                (found.book.title ?: found.book.fileName)
                        )
                        ScanResolution.UnknownBook ->
                            showProblem("Book ${parsed.bookId} not in library")
                    }
                }
            },
        )
    }

    val previewView = remember {
        PreviewView(context).apply {
            scaleType = PreviewView.ScaleType.FILL_CENTER
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
        }
    }
    val analysisExecutor = remember { Executors.newSingleThreadExecutor() }

    DisposableEffect(hasPermission) {
        var provider: ProcessCameraProvider? = null
        var disposed = false
        // The previous run of this effect (before permission) paused it.
        analyzer.paused = false
        if (hasPermission) {
            val future = ProcessCameraProvider.getInstance(context)
            future.addListener({
                // Left the screen before the provider was ready.
                if (disposed) return@addListener
                try {
                    val processProvider = future.get()
                    provider = processProvider
                    val preview = Preview.Builder().build().also {
                        it.setSurfaceProvider(previewView.surfaceProvider)
                    }
                    val analysis = ImageAnalysis.Builder()
                        .setResolutionSelector(
                            ResolutionSelector.Builder()
                                .setResolutionStrategy(
                                    ResolutionStrategy(
                                        Size(1280, 720),
                                        ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER,
                                    )
                                )
                                .build()
                        )
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .build()
                        .also { it.setAnalyzer(analysisExecutor, analyzer) }
                    val cam = processProvider.bindToLifecycle(
                        lifecycleOwner,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        analysis,
                    )
                    camera = cam
                    // Initial 1.8x zoom is applied by the zoomState
                    // observer above once a real range is reported.
                } catch (e: Exception) {
                    // No camera / provider failure: library stays usable.
                }
            }, ContextCompat.getMainExecutor(context))
        }
        onDispose {
            disposed = true
            analyzer.paused = true
            provider?.unbindAll()
            camera = null
        }
    }

    // Pinch-to-zoom + tap-to-focus on the PreviewView surface.
    // (PreviewView's built-in gestures only attach when bound through
    // its own lifecycle helper; we bind via ProcessCameraProvider, so
    // drive the same camera controls ourselves.)
    val scaleDetector = remember {
        ScaleGestureDetector(
            context,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScale(detector: ScaleGestureDetector): Boolean {
                    val current = zoomStateValue?.zoomRatio ?: zoomRatio
                    setZoom(current * detector.scaleFactor)
                    return true
                }
            },
        )
    }
    DisposableEffect(camera) {
        val cam = camera
        var downX = 0f
        var downY = 0f
        var downAt = 0L
        val listener = View.OnTouchListener { _, event ->
            scaleDetector.onTouchEvent(event)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = event.x
                    downY = event.y
                    downAt = SystemClock.uptimeMillis()
                }
                MotionEvent.ACTION_UP -> {
                    val dt = SystemClock.uptimeMillis() - downAt
                    val dist = hypot(
                        (event.x - downX).toDouble(),
                        (event.y - downY).toDouble(),
                    )
                    if (!scaleDetector.isInProgress && dt < 250 && dist < 24.0) {
                        cam?.cameraControl?.startFocusAndMetering(
                            FocusMeteringAction.Builder(
                                previewView.meteringPointFactory.createPoint(
                                    event.x, event.y
                                ),
                                FocusMeteringAction.FLAG_AF or FocusMeteringAction.FLAG_AE,
                            )
                                .setAutoCancelDuration(3, TimeUnit.SECONDS)
                                .build()
                        )
                    }
                }
            }
            true
        }
        if (cam != null) previewView.setOnTouchListener(listener)
        onDispose { previewView.setOnTouchListener(null) }
    }

    DisposableEffect(Unit) {
        onDispose {
            analyzer.close()
            analysisExecutor.shutdown()
        }
    }

    LaunchedEffect(camera, torchEnabled) {
        camera?.cameraControl?.enableTorch(torchEnabled)
    }

    LaunchedEffect(scanProblem) {
        if (scanProblem != null) {
            kotlinx.coroutines.delay(4_000L)
            scanProblem = null
        }
    }

    choice?.let { pending ->
        val dismiss = {
            dismissedChoice = pending.raw to SystemClock.uptimeMillis()
            choice = null
        }
        AlertDialog(
            onDismissRequest = dismiss,
            title = { Text("Which book?") },
            text = {
                Column {
                    pending.books.forEach { book ->
                        TextButton(onClick = {
                            choice = null
                            onOpenImage(book, pending.imageId)
                        }) {
                            Text(
                                listOfNotNull(book.title ?: book.fileName, book.author)
                                    .joinToString(" — ")
                            )
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = dismiss) { Text("Cancel") } },
        )
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (hasPermission) {
            // Pinch/tap gestures are handled by the PreviewView touch
            // listener above (bound via ProcessCameraProvider, so
            // PreviewView's own gesture attachment is inactive); the
            // zoom pills below drive the same camera zoom.
            AndroidView(factory = { previewView }, modifier = Modifier.fillMaxSize())
            // Debug bounding boxes (approximate preview-space mapping).
            if (debugOverlay && frameWidth > 0) {
                Canvas(Modifier.fillMaxSize()) {
                    // Same crop as the preview's FILL_CENTER.
                    val scale = maxOf(
                        size.width / frameWidth.toFloat(),
                        size.height / frameHeight.toFloat(),
                    )
                    val dx = (size.width - frameWidth * scale) / 2f
                    val dy = (size.height - frameHeight * scale) / 2f
                    for (det in lastDetections) {
                        val half = 60f
                        drawRect(
                            color = Color.White,
                            topLeft = Offset(
                                (det.centerX - half) * scale + dx,
                                (det.centerY - half) * scale + dy,
                            ),
                            size = UiSize(half * 2 * scale, half * 2 * scale),
                            style = androidx.compose.ui.graphics.drawscope.Stroke(width = 2f),
                        )
                    }
                }
            }
            // Center reticle (visual guide only; scanning is frame-wide
            // with center-preference when multiple codes are present).
            Box(
                Modifier
                    .align(Alignment.Center)
                    .size(230.dp)
                    .border(1.dp, Color.White.copy(alpha = 0.55f)),
            )
        }

        // Top bar: always available (library works without camera).
        // Black scrim + status-bar inset so it stays readable (and
        // tappable) over bright e-ink previews and below the system bar.
        Surface(
            color = Color.Black.copy(alpha = 0.65f),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .statusBarsPadding()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "XTCnator Companion",
                    style = MaterialTheme.typography.titleMedium,
                    color = Color.White,
                )
                Spacer(Modifier.weight(1f))
                TextButton(onClick = onOpenLibrary) {
                    Icon(Icons.AutoMirrored.Filled.List, contentDescription = "Library", tint = Color.White)
                    Text(" ${state.books.size}", color = Color.White)
                }
                IconButton(onClick = { showDebugSheet = true }) {
                    Icon(
                        Icons.Filled.Settings,
                        contentDescription = "Scan debug",
                        tint = Color.White,
                    )
                }
            }
        }

        if (!hasPermission) {
            Surface(
                color = Color(0xFF111111),
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.align(Alignment.Center).padding(24.dp),
            ) {
                Column(Modifier.padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        "Camera permission is needed to scan companion codes.",
                        color = Color.White,
                    )
                    Spacer(Modifier.size(12.dp))
                    Button(onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) }) {
                        Text("Grant camera")
                    }
                }
            }
        } else if (state.treeUri == null) {
            Surface(
                color = Color(0xFF111111),
                shape = RoundedCornerShape(16.dp),
                // Sit above the zoom pills + navigation bar instead of
                // overlapping them.
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(start = 16.dp, end = 16.dp, bottom = 76.dp),
            ) {
                Column(Modifier.padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        "Choose your .xtcimg folder to link scanned codes to books.",
                        color = Color.White,
                    )
                    Spacer(Modifier.size(10.dp))
                    Button(onClick = onPickFolder) { Text("Choose folder") }
                }
            }
        }

        // Unknown-book / missing-image pill (debounced by showProblem).
        AnimatedVisibility(
            visible = scanProblem != null,
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 116.dp),
        ) {
            val problem = scanProblem
            Surface(color = Color(0xFF222222), shape = RoundedCornerShape(24.dp)) {
                Row(
                    Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        problem.orEmpty(),
                        color = Color.White,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    TextButton(onClick = {
                        scanProblem = null
                        onReindex()
                    }) { Text("Re-index") }
                    TextButton(onClick = { scanProblem = null }) { Text("Dismiss") }
                }
            }
        }

        // Bottom controls: zoom pills + torch.
        Row(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (z in listOf(1f, 1.5f, 2f, 3f)) {
                val selected =
                    kotlin.math.abs((zoomStateValue?.zoomRatio ?: zoomRatio) - z) < 0.1f
                Surface(
                    color = if (selected) Color.White else Color(0xFF222222),
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.padding(horizontal = 4.dp),
                ) {
                    Text(
                        text = "${z}x",
                        color = if (selected) Color.Black else Color.White,
                        modifier = Modifier
                            .clickable { setZoom(z) }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    )
                }
            }
            Spacer(Modifier.size(8.dp))
            val hasFlash = camera?.cameraInfo?.hasFlashUnit() == true
            if (hasFlash) {
                Surface(
                    color = if (torchEnabled) Color.White else Color(0xFF222222),
                    shape = RoundedCornerShape(16.dp),
                ) {
                    Text(
                        text = "Torch",
                        color = if (torchEnabled) Color.Black else Color.White,
                        modifier = Modifier
                            .clickable { torchEnabled = !torchEnabled }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    )
                }
            }
        }

        if (showDebugSheet) {
            ModalBottomSheet(onDismissRequest = { showDebugSheet = false }) {
                Column(Modifier.fillMaxWidth().padding(20.dp)) {
                    Text("Scan debug", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.size(12.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Detection overlay", Modifier.weight(1f))
                        Switch(checked = debugOverlay, onCheckedChange = { debugOverlay = it })
                    }
                    Spacer(Modifier.size(8.dp))
                    Text("Last payload: ${lastPayload ?: "—"}")
                    Text("Latency: ${lastLatencyMs} ms")
                    Text("Detections in frame: ${lastDetections.size}")
                    Text("Zoom: ${"%.2f".format(zoomStateValue?.zoomRatio ?: zoomRatio)}x")
                    Spacer(Modifier.size(8.dp))
                    Text(
                        "Tip: 3 px/module codes (~44px) need steady focus at 1.8x+; " +
                            "4 px/module (~58px) is the reliable default on X4/X3.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Spacer(Modifier.size(16.dp))
                }
            }
        }
    }
}


