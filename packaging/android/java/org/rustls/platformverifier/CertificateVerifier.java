package org.rustls.platformverifier;

import android.content.Context;
import android.net.http.X509TrustManagerExtensions;
import java.io.ByteArrayInputStream;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.cert.CertificateException;
import java.security.cert.CertificateExpiredException;
import java.security.cert.CertificateFactory;
import java.security.cert.CertificateNotYetValidException;
import java.security.cert.X509Certificate;
import java.util.Arrays;
import java.util.Collections;
import java.util.Date;
import java.util.List;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;

final class CertificateVerifier {
    private CertificateVerifier() {}

    static VerificationResult verifyCertificateChain(
            Context context,
            String serverName,
            String authMethod,
            String[] allowedPurposes,
            byte[] ocspResponse,
            long time,
            byte[][] encodedChain) {
        X509Certificate[] chain;

        try {
            chain = parse(encodedChain);
        } catch (CertificateException refusal) {
            return new VerificationResult(
                    VerificationResult.INVALID_ENCODING, refusal.toString());
        }

        try {
            chain[0].checkValidity(new Date(time));

            if (!servesOneOf(chain[0], allowedPurposes)) {
                return new VerificationResult(
                        VerificationResult.INVALID_EXTENSION, "wrong purpose");
            }
        } catch (CertificateExpiredException | CertificateNotYetValidException refusal) {
            return new VerificationResult(VerificationResult.EXPIRED, refusal.toString());
        } catch (CertificateException refusal) {
            return new VerificationResult(
                    VerificationResult.INVALID_ENCODING, refusal.toString());
        }

        X509TrustManagerExtensions system = systemTrust();

        if (system == null) {
            return new VerificationResult(VerificationResult.UNAVAILABLE, "no trust store");
        }

        try {
            system.checkServerTrusted(chain, authMethod, serverName);
        } catch (CertificateException refusal) {
            return new VerificationResult(
                    VerificationResult.UNKNOWN_CERTIFICATE, refusal.toString());
        }

        return new VerificationResult(VerificationResult.OK, null);
    }

    private static X509Certificate[] parse(byte[][] encodedChain) throws CertificateException {
        CertificateFactory factory = CertificateFactory.getInstance("X.509");
        X509Certificate[] chain = new X509Certificate[encodedChain.length];

        for (int place = 0; place < encodedChain.length; place++) {
            chain[place] =
                    (X509Certificate)
                            factory.generateCertificate(
                                    new ByteArrayInputStream(encodedChain[place]));
        }

        return chain;
    }

    private static boolean servesOneOf(X509Certificate certificate, String[] allowedPurposes)
            throws CertificateException {
        List<String> purposes = certificate.getExtendedKeyUsage();

        return purposes == null
                || !Collections.disjoint(purposes, Arrays.asList(allowedPurposes));
    }

    private static X509TrustManagerExtensions systemTrust() {
        try {
            TrustManagerFactory factory =
                    TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());

            factory.init((KeyStore) null);

            for (TrustManager manager : factory.getTrustManagers()) {
                if (manager instanceof X509TrustManager) {
                    return new X509TrustManagerExtensions((X509TrustManager) manager);
                }
            }
        } catch (GeneralSecurityException refusal) {
            return null;
        }

        return null;
    }
}
