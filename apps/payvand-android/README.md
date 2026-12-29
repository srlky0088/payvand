# Payvand Android native shell

This module is a thin Java Activity/View front end. It deliberately has no
Kotlin, Jetpack Compose, Material Components, WebView, INTERNET permission,
or third-party Android UI runtime.

The Rust JNI library is built separately and copied to:

apps/payvand-android/app/src/main/jniLibs/<abi>/libpayvand_android_bridge.so

The default Gradle ABI is arm64-v8a. For x86_64 emulator UI smoke testing,
build the same Rust bridge for x86_64-linux-android and pass
-Ppayvand.abi=x86_64 to Gradle. That emulator smoke APK is a test artifact,
not the arm64 release APK.

Use Java 17, Android Gradle Plugin 9.4.0, Gradle 9.6.0,
compileSdk/targetSdk 36, minSdk 26 and NDK 28.2.13676358.
