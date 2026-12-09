package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

// Both reading surfaces use the same local preferences and page-turn keys.
final class ReadingWindow {
  interface Listener {
    void turn(boolean forward);

    void styleChanged(ReadingStyle style);

    void openBook();

    void findText();

    void stepSearch(int direction);

    void pageActions();

    void exportRange();

    void readerBack();

    default void goTo() {}

    default boolean adjustView(int key) {
      return false;
    }

    default boolean rightToLeft() {
      return false;
    }
  }

  private final Activity activity;
  private final ViewGroup top;
  private final View bottom, surface;
  private final Listener listener;
  private final SharedPreferences prefs;
  private boolean hidden;
  private int copyRequest;
  private int commandKey = KeyEvent.KEYCODE_UNKNOWN;
  private Runnable command;
  final ReadingStyle style;

  ReadingWindow(Activity activity, ViewGroup top, View bottom, View surface, Listener listener) {
    this.activity = activity;
    this.top = top;
    this.bottom = bottom;
    this.listener = listener;
    this.surface = surface;
    surface.setFocusableInTouchMode(true);
    surface.requestFocus();
    prefs = activity.getSharedPreferences("appearance", Activity.MODE_PRIVATE);
    style = new ReadingStyle(activity, this::applyStyle);
    applyStyle();
  }

  static android.widget.Button control(Activity activity, String label, Runnable action) {
    android.widget.Button b = new android.widget.Button(activity);
    float density = activity.getResources().getDisplayMetrics().density;
    int touch = Math.round(48 * density), pad = Math.round(10 * density);
    b.setText(label);
    b.setAllCaps(false);
    b.setSingleLine(true);
    b.setTextSize(15);
    b.setMinWidth(touch);
    b.setMinimumWidth(touch);
    b.setMinHeight(touch);
    b.setMinimumHeight(touch);
    b.setPadding(pad, 0, pad, 0);
    b.setStateListAnimator(null);
    b.setOnClickListener(v -> action.run());
    return b;
  }

  void applyStyle() {
    int theme = style.theme(), ink = style.ink();
    int chrome = new int[] {0xfff7f9f6, 0xfff3e8d1, 0xff232826, 0xffffffff}[theme];
    int accent = new int[] {0xff285e57, 0xff695021, 0xffa2d9c9, 0xff000000}[theme];
    int tint = new int[] {0xffdcece5, 0xffe3ce9f, 0xff344c47, 0xffdadada}[theme];
    top.setBackgroundColor(chrome);
    bottom.setBackgroundColor(chrome);
    colorControls((ViewGroup) top, ink, accent, tint);
    colorControls((ViewGroup) bottom, ink, accent, tint);
    if (bottom.getParent() instanceof View) ((View) bottom.getParent()).setBackgroundColor(chrome);
    View decor = activity.getWindow().getDecorView();
    int lights = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
    int flags = decor.getSystemUiVisibility();
    decor.setSystemUiVisibility(theme == ReadingStyle.DARK ? flags & ~lights : flags | lights);
    activity.getWindow().setStatusBarColor(chrome);
    activity.getWindow().setNavigationBarColor(chrome);
    activity.setTheme(
        theme == ReadingStyle.DARK
            ? android.R.style.Theme_Material_NoActionBar
            : android.R.style.Theme_Material_Light_NoActionBar);
    listener.styleChanged(style);
  }

  private static void colorControls(ViewGroup bar, int ink, int accent, int tint) {
    int[] focused = {android.R.attr.state_focused};
    int[] pressed = {android.R.attr.state_pressed};
    int[] normal = {};
    for (int i = 0; i < bar.getChildCount(); i++) {
      View view = bar.getChildAt(i);
      if (view instanceof TextView)
        ((TextView) view)
            .setTextColor(
                new android.content.res.ColorStateList(
                    new int[][] {{-android.R.attr.state_enabled}, normal},
                    new int[] {(ink & 0x00ffffff) | 0x80000000, ink}));
      if (view instanceof android.widget.Button) {
        android.graphics.drawable.StateListDrawable background =
            new android.graphics.drawable.StateListDrawable();
        android.graphics.drawable.GradientDrawable focus =
            new android.graphics.drawable.GradientDrawable();
        int scale = Math.max(1, Math.round(view.getResources().getDisplayMetrics().density));
        focus.setCornerRadius(5 * scale);
        focus.setStroke(2 * scale, accent);
        focus.setColor(tint);
        background.addState(focused, focus);
        background.addState(pressed, new android.graphics.drawable.ColorDrawable(tint));
        background.addState(
            normal,
            new android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT));
        view.setBackgroundTintList(null);
        view.setBackground(background);
      }
    }
  }

  boolean hidden() {
    return hidden;
  }

  void toggle() {
    hidden = !hidden;
    top.setVisibility(hidden ? View.GONE : View.VISIBLE);
    bottom.setVisibility(hidden ? View.GONE : View.VISIBLE);
    if (hidden) surface.requestFocus();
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

  static boolean shortDisplay(Activity activity) {
    return activity.getResources().getConfiguration().screenHeightDp < 510;
  }

  static void fitDialog(Activity activity, AlertDialog dialog) {
    if (shortDisplay(activity)) {
      dialog
          .getWindow()
          .setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
    }
    dialog
        .getWindow()
        .setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
  }

  static int inlineImeFlags(android.content.Context context) {
    // When little height is left, the keyboard can use its own full text editor.
    return context.getResources().getConfiguration().screenHeightDp < 400
        ? 0
        : android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI
            | android.view.inputmethod.EditorInfo.IME_FLAG_NO_FULLSCREEN;
  }

  static void fitInputDialog(Activity activity, AlertDialog dialog) {
    fitDialog(activity, dialog);
    if (shortDisplay(activity)) {
      // Resizing a short dialog above the keyboard can hide the active field
      // and drop its input connection. Keep the field in view while typing.
      dialog
          .getWindow()
          .setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN);
    }
  }

  boolean copyWithSource() {
    return copyWithSource(activity);
  }

  static boolean copyWithSource(Activity activity) {
    return activity
        .getSharedPreferences("appearance", Activity.MODE_PRIVATE)
        .getBoolean("copyWithSource", false);
  }

  java.util.function.Consumer<String> copyPassage(String quote) {
    int request = ++copyRequest;
    return source -> {
      if (request != copyRequest || activity.isFinishing() || activity.isDestroyed()) return;
      copyText(activity, source == null ? quote : quote + "\n\n— " + source);
    };
  }

  static void copyText(android.app.Activity activity, String text) {
    if (!copyText(activity, "Book passage", text)) {
      android.widget.Toast.makeText(
              activity,
              "Could not copy the passage to the clipboard. You can save the text from Extract.",
              android.widget.Toast.LENGTH_LONG)
          .show();
    }
  }

  static boolean copyText(Activity activity, String label, String text) {
    try {
      activity
          .getSystemService(android.content.ClipboardManager.class)
          .setPrimaryClip(android.content.ClipData.newPlainText(label, text));
      return true;
    } catch (RuntimeException e) {
      return false;
    }
  }

  void options() {
    boolean volume = prefs.getBoolean("volumeTurns", false);
    new AlertDialog.Builder(activity)
        .setTitle("Reading options")
        .setMultiChoiceItems(
            new String[] {"Volume buttons turn pages", "Copy with source reference"},
            new boolean[] {volume, copyWithSource()},
            (d, i, enabled) ->
                prefs.edit().putBoolean(i == 0 ? "volumeTurns" : "copyWithSource", enabled).apply())
        .setNeutralButton("Appearance", (d, w) -> style.options(activity instanceof ReaderActivity))
        .setPositiveButton("Done", null)
        .show();
  }

  void help() {
    new AlertDialog.Builder(activity)
        .setTitle("Keyboard controls")
        .setMessage(
            "Tab and Shift+Tab move between controls. Enter activates them. F6 switches between the"
                + " toolbar and the page. Page Up and Page Down turn pages. Space advances while"
                + " reading. Left and Right also turn pages while reading. Ctrl+Shift+E selects or"
                + " exports a text range. F7 opens page actions. Use Shift and the arrow keys to"
                + " select text. F9 hides or shows controls. Ctrl+O opens a book, Ctrl+F finds"
                + " text, Ctrl+Shift+C copies the current Find match. F3 and Shift+F3 visit"
                + " matches, and Alt+Left returns to the previous place. In a PDF or comic, Ctrl+G"
                + " goes to a page, + and − zoom, and Shift+arrows pan.")
        .setPositiveButton("Close", null)
        .show();
  }

  boolean key(KeyEvent event, boolean ready) {
    int code = event.getKeyCode();
    if (command != null && code == commandKey && event.getAction() == KeyEvent.ACTION_UP) {
      Runnable finish = command;
      command = null;
      if (!event.isCanceled()) finish.run();
      return true;
    }
    Runnable action;
    boolean reading = surface.hasFocus() || activity.getCurrentFocus() == null || hidden;
    if (event.hasModifiers(KeyEvent.META_CTRL_ON) && code == KeyEvent.KEYCODE_O)
      action = listener::openBook;
    else if (event.hasNoModifiers() && code == KeyEvent.KEYCODE_F1) action = this::help;
    else if (event.hasNoModifiers() && code == KeyEvent.KEYCODE_F6)
      action =
          () -> {
            if (reading) {
              if (hidden) toggle();
              top.getChildAt(0).requestFocusFromTouch();
            } else surface.requestFocus();
          };
    else if (!ready) return false;
    else if (event.hasModifiers(KeyEvent.META_CTRL_ON) && code == KeyEvent.KEYCODE_F)
      action = listener::findText;
    else if (event.hasModifiers(KeyEvent.META_CTRL_ON | KeyEvent.META_SHIFT_ON)
        && code == KeyEvent.KEYCODE_E) action = listener::exportRange;
    else if (code == KeyEvent.KEYCODE_F3
        && (event.hasNoModifiers() || event.hasModifiers(KeyEvent.META_SHIFT_ON)))
      action = () -> listener.stepSearch(event.isShiftPressed() ? -1 : 1);
    else if (event.hasModifiers(KeyEvent.META_CTRL_ON) && code == KeyEvent.KEYCODE_G)
      action = listener::goTo;
    else if (event.hasModifiers(KeyEvent.META_ALT_ON) && code == KeyEvent.KEYCODE_DPAD_LEFT)
      action = listener::readerBack;
    else if (reading
        && !event.isCtrlPressed()
        && !event.isAltPressed()
        && (code == KeyEvent.KEYCODE_PLUS
            || code == KeyEvent.KEYCODE_EQUALS
            || code == KeyEvent.KEYCODE_MINUS
            || (event.isShiftPressed()
                && code >= KeyEvent.KEYCODE_DPAD_UP
                && code <= KeyEvent.KEYCODE_DPAD_RIGHT))) {
      if (event.getAction() == KeyEvent.ACTION_DOWN) return listener.adjustView(code);
      return true;
    } else if (!event.hasNoModifiers()) return false;
    else
      switch (code) {
        case KeyEvent.KEYCODE_F7:
          action = listener::pageActions;
          break;
        case KeyEvent.KEYCODE_F9:
          action = this::toggle;
          break;
        case KeyEvent.KEYCODE_ESCAPE:
          if (!hidden && reading) return false;
          action =
              () -> {
                if (hidden) toggle();
                surface.requestFocus();
              };
          break;
        case KeyEvent.KEYCODE_DPAD_RIGHT:
        case KeyEvent.KEYCODE_DPAD_LEFT:
          if (!reading) return false;
          action =
              () -> listener.turn((code == KeyEvent.KEYCODE_DPAD_RIGHT) != listener.rightToLeft());
          break;
        case KeyEvent.KEYCODE_SPACE:
          if (!reading) return false;
          action = () -> listener.turn(true);
          break;
        case KeyEvent.KEYCODE_PAGE_DOWN:
        case KeyEvent.KEYCODE_PAGE_UP:
          action = () -> listener.turn(code == KeyEvent.KEYCODE_PAGE_DOWN);
          break;
        case KeyEvent.KEYCODE_VOLUME_DOWN:
        case KeyEvent.KEYCODE_VOLUME_UP:
          if (!prefs.getBoolean("volumeTurns", false)) return false;
          action = () -> listener.turn(code == KeyEvent.KEYCODE_VOLUME_DOWN);
          break;
        default:
          return false;
      }
    if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
      commandKey = code;
      command = action;
    }
    return true;
  }
}
