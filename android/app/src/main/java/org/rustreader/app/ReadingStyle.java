package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.os.Build;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Locale;

final class ReadingStyle {
  static final int LIGHT = 0, SEPIA = 1, DARK = 2, CONTRAST = 3;
  private static final String[] THEMES = {"Light", "Sepia", "Dark", "High contrast"};
  private static final String[] KEYS = {"textSize", "family", "leading", "margin", "theme"};
  private static final int[] SIZES = {16, 18, 21, 24, 28, 32, 38};
  private static final String[] FAMILIES = {"Serif", "Sans serif"};
  private static final String[] LEADING = {"Standard", "Relaxed", "Wide"};
  private static final String[] MARGINS = {"Narrow", "Standard", "Wide"};
  private final Activity activity;
  private final SharedPreferences defaults;
  private SharedPreferences book;
  private final int defaultTheme;
  private final Runnable changed;

  ReadingStyle(Activity activity, Runnable changed) {
    this.activity = activity;
    this.changed = changed;
    defaults = activity.getSharedPreferences("appearance", Activity.MODE_PRIVATE);
    String brand = (Build.MANUFACTURER + " " + Build.BRAND).toLowerCase(Locale.ROOT);
    defaultTheme =
        defaults.getBoolean("highContrast", brand.contains("onyx") || brand.contains("boox"))
            ? CONTRAST
            : LIGHT;
  }

  void open(SharedPreferences position) {
    book = position;
    if (!book.contains("readingStyleVersion")) {
      SharedPreferences.Editor edit = book.edit().putInt("readingStyleVersion", 1);
      int legacy = book.getInt("font", 21);
      if (legacy != 21) edit.putInt("textSize", legacy);
      edit.apply();
    }
    changed.run();
  }

  private int value(String key, int fallback) {
    int base = defaults.getInt(key, fallback);
    return book == null ? base : book.getInt(key, base);
  }

  int size() {
    return Math.max(14, Math.min(42, value("textSize", 21)));
  }

  boolean sans() {
    return value("family", 0) == 1;
  }

  private int leading() {
    return Math.max(0, Math.min(2, value("leading", 0)));
  }

  private int margin() {
    return Math.max(0, Math.min(2, value("margin", 1)));
  }

  float lineSpacing() {
    return 1f + leading() * 0.2f;
  }

  int marginDp() {
    return new int[] {8, 18, 36}[margin()];
  }

  int theme() {
    return Math.max(0, Math.min(3, value("theme", defaultTheme)));
  }

  int paper() {
    return new int[] {0xfffaf9f4, 0xffeddcb8, 0xff1d1e20, 0xffffffff}[theme()];
  }

  int ink() {
    return new int[] {0xff171717, 0xff3c2b1a, 0xffe2e2e2, 0xff000000}[theme()];
  }

  void setSize(int size) {
    set("textSize", size);
  }

  private void set(String key, int value) {
    if (book == null) return;
    book.edit().putInt(key, value).apply();
    changed.run();
  }

  private void choose(String title, String key, String[] choices, int selected, int[] values) {
    new AlertDialog.Builder(activity)
        .setTitle(title)
        .setSingleChoiceItems(
            choices,
            selected,
            (dialog, i) -> {
              set(key, values == null ? i : values[i]);
              dialog.dismiss();
            })
        .setNegativeButton("Cancel", null)
        .show();
  }

  void options(boolean epub) {
    ArrayList<String> labels = new ArrayList<>();
    if (epub) {
      labels.add("Text size · " + size());
      labels.add("Font · " + FAMILIES[sans() ? 1 : 0]);
      labels.add("Line spacing · " + LEADING[leading()]);
      labels.add("Margins · " + MARGINS[margin()]);
    }
    labels.add("Appearance · " + THEMES[theme()]);
    labels.add("Use device defaults");
    labels.add("Set as device defaults");
    new AlertDialog.Builder(activity)
        .setTitle(epub ? "Reading appearance" : "Appearance")
        .setItems(
            labels.toArray(new String[0]),
            (d, index) -> {
              switch (epub ? index : index + 4) {
                case 0:
                  String[] names = new String[SIZES.length];
                  for (int i = 0; i < names.length; i++) names[i] = String.valueOf(SIZES[i]);
                  choose("Text size", "textSize", names, Arrays.binarySearch(SIZES, size()), SIZES);
                  break;
                case 1:
                  choose("Font", "family", FAMILIES, sans() ? 1 : 0, null);
                  break;
                case 2:
                  choose("Line spacing", "leading", LEADING, leading(), null);
                  break;
                case 3:
                  choose("Margins", "margin", MARGINS, margin(), null);
                  break;
                case 4:
                  choose("Appearance", "theme", THEMES, theme(), null);
                  break;
                case 5:
                  useDefaults(epub);
                  break;
                case 6:
                  SharedPreferences.Editor edit = defaults.edit().putInt("theme", theme());
                  if (epub)
                    edit.putInt("textSize", size())
                        .putInt("family", sans() ? 1 : 0)
                        .putInt("leading", leading())
                        .putInt("margin", margin());
                  edit.apply();
                  useDefaults(epub);
                  break;
              }
            })
        .setNegativeButton("Close", null)
        .show();
  }

  private void useDefaults(boolean epub) {
    SharedPreferences.Editor edit = book.edit();
    for (String key : KEYS) if (epub || key.equals("theme")) edit.remove(key);
    edit.apply();
    changed.run();
  }
}
