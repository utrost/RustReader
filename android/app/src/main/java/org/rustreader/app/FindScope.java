package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.view.View;
import android.widget.*;
import java.util.Locale;
import java.util.Objects;

/** Absolute, zero-based interval of pages or spine chapters. End is exclusive. */
final class FindScope {
  final int start, end;

  FindScope(int start, int end) {
    this.start = start;
    this.end = end;
  }

  int size() {
    return end - start;
  }

  int origin(int reading) {
    return reading >= start && reading < end ? reading : start;
  }

  int step(int from, long delta) {
    return start + (int) Math.floorMod((long) from - start + delta, (long) size());
  }

  String label(String unit) {
    return size() == 1 ? unit + " " + (start + 1) : unit + "s " + (start + 1) + "–" + end;
  }

  @Override
  public boolean equals(Object other) {
    if (!(other instanceof FindScope)) return false;
    FindScope s = (FindScope) other;
    return start == s.start && end == s.end;
  }

  @Override
  public int hashCode() {
    return Objects.hash(start, end);
  }

  interface Apply {
    void update(boolean matchCase, boolean words, FindScope scope);
  }

  static void options(
      Activity activity,
      String unit,
      int current,
      int count,
      boolean matchCase,
      boolean words,
      FindScope saved,
      Apply apply) {
    ScrollView scroll = new ScrollView(activity);
    LinearLayout form = new LinearLayout(activity);
    int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
    form.setPadding(pad, 0, pad, 0);
    form.setOrientation(LinearLayout.VERTICAL);
    form.setFocusableInTouchMode(true);
    scroll.addView(form);
    CheckBox caseBox = new CheckBox(activity), wordBox = new CheckBox(activity);
    caseBox.setText("Match case");
    caseBox.setChecked(matchCase);
    form.addView(caseBox);
    wordBox.setText("Whole words");
    wordBox.setChecked(words);
    form.addView(wordBox);
    TextView title = new TextView(activity);
    title.setText("Search in");
    form.addView(title);
    RadioGroup options = new RadioGroup(activity);
    form.addView(options);
    String lower = unit.toLowerCase(Locale.ROOT);
    RadioButton all = choice(options, "Entire book"),
        here = choice(options, "This " + lower + " (" + (current + 1) + ")");
    RadioButton custom = choice(options, "Choose " + lower + "s…");
    SectionRange range =
        new SectionRange(
            activity,
            saved == null ? current + 1 : saved.start + 1,
            saved == null ? Math.min(current + 2, count) : saved.end,
            count);
    form.addView(range);
    options.setOnCheckedChangeListener(
        (group, id) -> range.setVisibility(id == custom.getId() ? View.VISIBLE : View.GONE));
    options.check(
        saved == null
            ? all.getId()
            : saved.start == current && saved.size() == 1 ? here.getId() : custom.getId());
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Search options")
            .setView(scroll)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Apply", null)
            .create();
    dialog.setOnShowListener(
        d ->
            dialog
                .getButton(AlertDialog.BUTTON_POSITIVE)
                .setOnClickListener(
                    v -> {
                      FindScope scope = null;
                      if (here.isChecked()) scope = new FindScope(current, current + 1);
                      else if (custom.isChecked()) {
                        int[] limits = range.read();
                        if (limits == null) return;
                        scope = new FindScope(limits[0] - 1, limits[1]);
                      }
                      dialog.dismiss();
                      apply.update(caseBox.isChecked(), wordBox.isChecked(), scope);
                    }));
    dialog.show();
    ReadingWindow.fitInputDialog(activity, dialog);
  }

  private static RadioButton choice(RadioGroup group, String label) {
    RadioButton button = new RadioButton(group.getContext());
    button.setId(View.generateViewId());
    button.setText(label);
    group.addView(button);
    return button;
  }
}
