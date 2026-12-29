package com.srlky0088.payvand;

final class NativeBridge {
    static {
        System.loadLibrary("payvand_android_bridge");
    }

    private NativeBridge() {
    }

    static native boolean nativeCoreSelfCheck();
}
