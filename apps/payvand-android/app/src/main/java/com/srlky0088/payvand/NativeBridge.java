package com.srlky0088.payvand;

final class NativeBridge {
    static {
        System.loadLibrary("payvand_android_bridge");
    }

    private NativeBridge() {
    }

    static native boolean nativeCoreSelfCheck();

    static native String nativeCreateDocument(
            String dataDirectory, String title, String subject, String body, String kind);

    static native String nativeListDocuments(String dataDirectory);

    static native int nativeIdentityCount(String dataDirectory);
}
