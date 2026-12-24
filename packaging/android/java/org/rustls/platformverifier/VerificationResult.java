package org.rustls.platformverifier;

final class VerificationResult {
    static final int OK = 0;
    static final int UNAVAILABLE = 1;
    static final int EXPIRED = 2;
    static final int UNKNOWN_CERTIFICATE = 3;
    static final int INVALID_ENCODING = 5;
    static final int INVALID_EXTENSION = 6;

    final int code;
    final String message;

    VerificationResult(int code, String message) {
        this.code = code;
        this.message = message;
    }
}
