# ONNX Runtime calls into its Java classes from native code.
-keep class ai.onnxruntime.** { *; }
-dontwarn ai.onnxruntime.**
# The hidden-content check's native code is found by these names.
-keep class app.tags.hidden.Stego { native <methods>; }
