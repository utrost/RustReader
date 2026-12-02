package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.os.Build;
import android.view.KeyEvent;
import android.view.View;
import java.util.Locale;

// Both reading surfaces use the same local preferences and page-turn keys.
final class ReadingWindow {
  interface Listener {
    void turn(boolean forward);

    void contrast(boolean high);
  }

  private final Activity activity;
  private final View top, bottom;
  private final Listener listener;
  private final SharedPreferences prefs;
  private boolean hidden;

  ReadingWindow(Activity activity, View top, View bottom, Listener listener) {
    this.activity = activity;
    this.top = top;
    this.bottom = bottom;
    this.listener = listener;
    prefs = activity.getSharedPreferences("appearance", Activity.MODE_PRIVATE);
  }

  boolean highContrast() {
    String brand = (Build.MANUFACTURER + " " + Build.BRAND).toLowerCase(Locale.ROOT);
    return prefs.getBoolean("highContrast", brand.contains("onyx") || brand.contains("boox"));
  }

  boolean hidden() {
    return hidden;
  }

  void toggle() {
    hidden = !hidden;
    top.setVisibility(hidden ? View.GONE : View.VISIBLE);
    bottom.setVisibility(hidden ? View.GONE : View.VISIBLE);
    View decor = activity.getWindow().getDecorView();
    if (hidden)
      decor.setSystemUiVisibility(
          decor.getSystemUiVisibility()
              | View.SYSTEM_UI_FLAG_FULLSCREEN
              | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
              | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
    else
      decor.setSystemUiVisibility(
          decor.getSystemUiVisibility()
              & ~(View.SYSTEM_UI_FLAG_FULLSCREEN
                  | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                  | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY));
  }

  void options() {
    boolean[] checked = {highContrast(), prefs.getBoolean("volumeTurns", false)};
    new AlertDialog.Builder(activity)
        .setTitle("Reading options")
        .setMultiChoiceItems(
            new String[] {"High contrast for e-ink", "Volume buttons turn pages"},
            checked,
            (dialog, i, enabled) -> {
              prefs.edit().putBoolean(i == 0 ? "highContrast" : "volumeTurns", enabled).apply();
              if (i == 0) listener.contrast(enabled);
            })
        .setPositiveButton("Done", null)
        .show();
  }

  boolean key(KeyEvent event) {
    boolean forward;
    switch (event.getKeyCode()) {
      case KeyEvent.KEYCODE_PAGE_DOWN:
      case KeyEvent.KEYCODE_DPAD_RIGHT:
        forward = true;
        break;
      case KeyEvent.KEYCODE_PAGE_UP:
      case KeyEvent.KEYCODE_DPAD_LEFT:
        forward = false;
        break;
      case KeyEvent.KEYCODE_VOLUME_DOWN:
      case KeyEvent.KEYCODE_VOLUME_UP:
        if (!prefs.getBoolean("volumeTurns", false)) return false;
        forward = event.getKeyCode() == KeyEvent.KEYCODE_VOLUME_DOWN;
        break;
      default:
        return false;
    }
    // Android may consume the first navigation key-down when leaving touch mode.
    if (event.getAction() == KeyEvent.ACTION_UP && !event.isCanceled()) listener.turn(forward);
    return true;
  }
}
