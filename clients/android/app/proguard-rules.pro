# Keep LinuxLive AccessibilityService and public entry points
-keep class io.linuxlive.android.accessibility.LinuxLiveAccessibilityService { *; }
-keep class io.linuxlive.android.MainActivity { *; }

# OkHttp / Okio
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn javax.annotation.**
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
-keepattributes Signature, InnerClasses, EnclosingMethod
-keepattributes RuntimeVisibleAnnotations, RuntimeVisibleParameterAnnotations

# Android org.json
-keep class org.json.** { *; }
