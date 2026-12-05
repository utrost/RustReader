package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.*;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;

/** Keeps More reachable as the window width or system font size changes. */
final class ReaderToolbar extends LinearLayout {
  private static final class Item {
    final Button button;
    final int priority;
    final String menuName;
    boolean available = true;

    Item(Button button, int priority, String menuName) {
      this.button = button;
      this.priority = priority;
      this.menuName = menuName;
    }
  }

  private final Activity activity;
  private final ArrayList<Item> priority = new ArrayList<>();
  private final TextView title;
  private Button more;

  ReaderToolbar(Activity activity) {
    super(activity);
    this.activity = activity;
    setGravity(Gravity.CENTER_VERTICAL);
    int pad = dp(6);
    setPadding(pad, 0, pad, 0);
    title = new TextView(activity);
    title.setSingleLine(true);
    title.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
    title.setEllipsize(TextUtils.TruncateAt.END);
    title.setPadding(pad, 0, pad, 0);
    addView(title, new LayoutParams(0, -2, 1));
  }

  private int dp(int value) {
    return Math.round(value * getResources().getDisplayMetrics().density);
  }

  void title(String name) {
    title.setText(name);
  }

  Button add(String label, String menuName, int rank, Runnable run) {
    Button b = ReadingWindow.control(activity, label, run);
    addView(b, indexOfChild(title));
    priority.add(new Item(b, rank, menuName));
    priority.sort(Comparator.comparingInt(item -> item.priority));
    return b;
  }

  void more(Runnable action) {
    more = ReadingWindow.control(activity, "More", action);
    addView(more);
  }

  void available(Button button, boolean available) {
    for (Item item : priority) if (item.button == button) item.available = available;
    requestLayout();
  }

  @Override
  protected void onMeasure(int width, int height) {
    if (more == null || MeasureSpec.getMode(width) == MeasureSpec.UNSPECIFIED) {
      super.onMeasure(width, height);
      return;
    }
    int free = MeasureSpec.getSize(width) - getPaddingLeft() - getPaddingRight();
    int natural = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
    more.measure(natural, natural);
    free -= more.getMeasuredWidth();
    for (Item item : priority) {
      Button b = item.button;
      b.measure(natural, natural);
      boolean show = item.available && b.getMeasuredWidth() <= free;
      if (show) free -= b.getMeasuredWidth();
      b.setVisibility(show ? View.VISIBLE : View.GONE);
    }
    // A clipped sliver of a title makes it harder to read the toolbar.
    title.setVisibility(free >= dp(108) && title.length() != 0 ? View.VISIBLE : View.INVISIBLE);
    super.onMeasure(width, height);
  }

  void showMore(LinkedHashMap<String, Runnable> actions) {
    LinkedHashMap<String, Runnable> all = new LinkedHashMap<>();
    for (Item item : priority) {
      if (item.available && item.button.isEnabled() && item.button.getVisibility() == View.GONE) {
        String name = item.menuName == null ? item.button.getText().toString() : item.menuName;
        all.put(name, () -> item.button.performClick());
      }
    }
    all.putAll(actions);
    menu("More", all);
  }

  void menu(String title, LinkedHashMap<String, Runnable> all) {
    String[] labels = all.keySet().toArray(new String[0]);
    new AlertDialog.Builder(activity)
        .setTitle(title)
        .setItems(labels, (dialog, i) -> all.get(labels[i]).run())
        .setNegativeButton("Close", null)
        .show();
  }
}
