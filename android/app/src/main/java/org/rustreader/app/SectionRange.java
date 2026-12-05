package org.rustreader.app;

import android.content.Context;
import android.text.InputType;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.*;

/** Inclusive, one-based range of physical pages or spine chapters. */
final class SectionRange extends LinearLayout {
  static String progress(String unit, int first, int current, int last) {
    String section = unit + " " + current;
    return first == last
        ? section
        : section + " (" + (current - first + 1) + " of " + (last - first + 1) + ")";
  }

  private final int count;
  private final EditText first, last;

  SectionRange(Context context, int from, int through, int count) {
    super(context);
    this.count = count;
    setOrientation(VERTICAL);
    setFocusableInTouchMode(true);
    int pad = Math.round(20 * getResources().getDisplayMetrics().density);
    setPadding(pad, pad / 2, pad, 0);
    boolean sideBySide =
        getResources().getConfiguration().screenWidthDp
                / getResources().getConfiguration().fontScale
            >= 360;
    LinearLayout numbers = new LinearLayout(context);
    numbers.setOrientation(sideBySide ? HORIZONTAL : VERTICAL);
    addView(numbers);
    first = field(numbers, "From", from, sideBySide);
    last = field(numbers, "Through", through, sideBySide);
    first.setNextFocusForwardId(last.getId());
    // Let landscape keyboards present a full numeric editor when little height is left.
    int embedded =
        getResources().getConfiguration().screenHeightDp < 400
            ? 0
            : EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
    first.setImeOptions(embedded | EditorInfo.IME_ACTION_NEXT);
    last.setImeOptions(embedded | EditorInfo.IME_ACTION_DONE);
  }

  ScrollView scrollable() {
    ScrollView scroll = new ScrollView(getContext());
    scroll.addView(this);
    return scroll;
  }

  private EditText field(LinearLayout numbers, String label, int n, boolean sideBySide) {
    LinearLayout group = new LinearLayout(getContext());
    group.setOrientation(VERTICAL);
    numbers.addView(group, sideBySide ? new LayoutParams(0, -2, 1) : new LayoutParams(-1, -2));
    TextView caption = new TextView(getContext());
    caption.setText(label);
    group.addView(caption);
    EditText input = new EditText(getContext());
    input.setId(View.generateViewId());
    caption.setLabelFor(input.getId());
    input.setSingleLine(true);
    input.setInputType(InputType.TYPE_CLASS_NUMBER);
    input.setSelectAllOnFocus(true);
    input.setText(Integer.toString(n));
    group.addView(input);
    return input;
  }

  private int number(EditText field, int min) {
    try {
      int n = Integer.parseInt(field.getText().toString());
      if (n >= min && n <= count) return n;
    } catch (NumberFormatException ignored) {
    }
    field.setError("Enter " + min + " through " + count);
    field.requestFocus();
    field.selectAll();
    return 0;
  }

  int[] read() {
    int a = number(first, 1);
    if (a == 0) return null;
    int b = number(last, a);
    return b == 0 ? null : new int[] {a, b};
  }
}
