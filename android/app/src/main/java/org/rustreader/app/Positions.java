package org.rustreader.app;

import android.content.Context;
import android.content.SharedPreferences;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

// Only books opened on this device have a position. Updating one book never
// parses or rewrites the positions of thousands of other documents.
final class Positions {
  private static final char[] HEX = "0123456789abcdef".toCharArray();

  static String hash(String key) {
    try {
      byte[] digest =
          MessageDigest.getInstance("SHA-256").digest(key.getBytes(StandardCharsets.UTF_8));
      char[] output = new char[digest.length * 2];
      for (int i = 0; i < digest.length; i++) {
        int value = digest[i] & 255;
        output[2 * i] = HEX[value >>> 4];
        output[2 * i + 1] = HEX[value & 15];
      }
      return new String(output);
    } catch (NoSuchAlgorithmException e) {
      throw new AssertionError(e);
    }
  }

  static SharedPreferences app(Context context) {
    SharedPreferences app = context.getSharedPreferences("reader-app", Context.MODE_PRIVATE);
    if (!app.contains("initialized")) {
      String last =
          context.getSharedPreferences("reader", Context.MODE_PRIVATE).getString("last", null);
      app.edit().putString("last", last).putBoolean("initialized", true).apply();
    }
    return app;
  }

  static SharedPreferences book(Context context, String identity) {
    SharedPreferences position =
        context.getSharedPreferences("position-" + hash(identity), Context.MODE_PRIVATE);
    if (position.contains("spine") || position.contains("page")) return position;
    SharedPreferences old = context.getSharedPreferences("reader", Context.MODE_PRIVATE);
    String prefix = identity + "#";
    SharedPreferences.Editor copy = position.edit();
    if (old.contains(prefix + "spine")) {
      copy.putString("spine", old.getString(prefix + "spine", ""))
          .putInt("offset", old.getInt(prefix + "offset", 0))
          .putInt("figure", old.getInt(prefix + "figure", -1))
          .putInt("font", old.getInt(prefix + "font", 21))
          .apply();
    } else if (old.contains(prefix + "page")) {
      copy.putInt("page", old.getInt(prefix + "page", 0))
          .putBoolean("spread", old.getBoolean(prefix + "spread", false))
          .putBoolean("fitPage", old.getBoolean(prefix + "fitPage", false))
          .putFloat("zoom", old.getFloat(prefix + "zoom", 1))
          .putFloat("x", old.getFloat(prefix + "x", 0))
          .putFloat("y", old.getFloat(prefix + "y", 0))
          .apply();
    }
    return position;
  }

  // A file-manager URI and a system-picker URI can refer to the same inode.
  // Partition these small aliases so a lookup reads only a fraction of them.
  static SharedPreferences aliases(Context context, String key) {
    return context.getSharedPreferences(
        "document-ids-" + hash(key).substring(0, 2), Context.MODE_PRIVATE);
  }

  static String alias(Context context, String key, String fallback) {
    String value = aliases(context, key).getString(key, null);
    if (value != null) return value;
    return context
        .getSharedPreferences("document-identities", Context.MODE_PRIVATE)
        .getString(key, fallback);
  }

  private Positions() {}
}
