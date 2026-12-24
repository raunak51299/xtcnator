# ML Kit barcode scanning (bundled native + Java APIs).
-keep class com.google.mlkit.vision.** { *; }
-keep class com.google.android.gms.internal.mlkit_vision_barcode.** { *; }
-keep class com.google.android.gms.internal.mlkit_vision_common.** { *; }
# kotlinx.serialization generated serializers for the manifest model.
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.**
-keepclassmembers class com.xtc.imageviewer.data.** {
    *** Companion;
}
-keepclasseswithmembers class com.xtc.imageviewer.data.** {
    kotlinx.serialization.KSerializer serializer(...);
}
