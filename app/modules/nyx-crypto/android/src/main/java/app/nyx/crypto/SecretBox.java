package app.nyx.crypto;

import java.util.Arrays;
import org.bouncycastle.crypto.engines.XSalsa20Engine;
import org.bouncycastle.crypto.macs.Poly1305;
import org.bouncycastle.crypto.params.KeyParameter;
import org.bouncycastle.crypto.params.ParametersWithIV;

/**
 * NaCl secretbox (XSalsa20-Poly1305) — то же, что nacl.box.after / nacl.box.open.after в tweetnacl, только в десятки раз быстрее.
 * Сами шифры — из Bouncy Castle. Формат: nonce(24) + метка(16) + шифротекст.
 */
public final class SecretBox {
  private static final int KEY = 32, NONCE = 24, TAG = 16;

  private SecretBox() {}

  /** Открытые байты или null: подделано, испорчено или не тем ключом. */
  public static byte[] open(byte[] key, byte[] data) {
    if (key.length != KEY || data.length < NONCE + TAG) return null;
    int n = data.length - NONCE - TAG;
    XSalsa20Engine salsa = new XSalsa20Engine();
    byte[] tag = new byte[TAG];
    Poly1305 poly = start(salsa, key, Arrays.copyOf(data, NONCE));
    poly.update(data, NONCE + TAG, n);
    poly.doFinal(tag, 0);
    // сначала метка, потом расшифровка; сравнение — за одинаковое время
    if (!org.bouncycastle.util.Arrays.constantTimeAreEqual(TAG, tag, 0, data, NONCE)) return null;
    byte[] out = new byte[n];
    salsa.processBytes(data, NONCE + TAG, n, out, 0);
    return out;
  }

  /** nonce + метка + шифротекст. Каждый nonce — только один раз. */
  public static byte[] seal(byte[] key, byte[] nonce, byte[] plain) {
    if (key.length != KEY || nonce.length != NONCE) throw new IllegalArgumentException("key/nonce");
    byte[] out = Arrays.copyOf(nonce, NONCE + TAG + plain.length);
    XSalsa20Engine salsa = new XSalsa20Engine();
    Poly1305 poly = start(salsa, key, nonce);
    salsa.processBytes(plain, 0, plain.length, out, NONCE + TAG);
    poly.update(out, NONCE + TAG, plain.length);
    poly.doFinal(out, NONCE);
    return out;
  }

  /** Первые 32 байта потока — ключ метки, дальше — данные. */
  private static Poly1305 start(XSalsa20Engine salsa, byte[] key, byte[] nonce) {
    salsa.init(true, new ParametersWithIV(new KeyParameter(key), nonce));
    byte[] mac = new byte[KEY];
    salsa.processBytes(mac, 0, KEY, mac, 0);
    Poly1305 poly = new Poly1305();
    poly.init(new KeyParameter(mac));
    return poly;
  }
}
