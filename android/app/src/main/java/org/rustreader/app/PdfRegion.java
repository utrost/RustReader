package org.rustreader.app;

import android.app.*;
import android.text.InputType;
import android.view.View;
import android.widget.*;
import java.util.Locale;

final class PdfRegion {
  enum Action {
    COPY_IMAGE,
    COPY_TEXT,
    SAVE
  }

  interface Selected {
    void accept(Action action, float[] bounds);
  }

  static void show(Activity activity, int page, float[] initial, Runnable draw, Selected selected) {
    LinearLayout form = new LinearLayout(activity);
    form.setOrientation(LinearLayout.VERTICAL);
    int pad = Math.round(16 * activity.getResources().getDisplayMetrics().density);
    form.setPadding(pad, 0, pad, 0);
    form.setFocusableInTouchMode(true);
    LinearLayout row = null;
    EditText[] fields = new EditText[4];
    String[] labels = {"Left (%)", "Top (%)", "Right (%)", "Bottom (%)"};
    for (int i = 0; i < 4; i++) {
      if (i % 2 == 0) {
        row = new LinearLayout(activity);
        form.addView(row);
      }
      LinearLayout column = new LinearLayout(activity);
      column.setOrientation(LinearLayout.VERTICAL);
      row.addView(column, new LinearLayout.LayoutParams(0, -2, 1));
      TextView label = new TextView(activity);
      label.setText(labels[i]);
      column.addView(label);
      EditText field = new EditText(activity);
      field.setSingleLine(true);
      field.setSelectAllOnFocus(true);
      field.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
      field.setId(View.generateViewId());
      label.setLabelFor(field.getId());
      field.setText(String.format(Locale.ROOT, "%.2f", initial[i] * 100));
      column.addView(field);
      fields[i] = field;
    }
    ScrollView scroll = new ScrollView(activity);
    scroll.addView(form);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Region · Page " + (page + 1))
            .setView(scroll)
            .setNegativeButton("Cancel", null)
            .setNeutralButton("Draw on page", (d, w) -> draw.run())
            .create();
    for (Action action : Action.values()) {
      Button b = new Button(activity);
      b.setText(
          action == Action.COPY_IMAGE
              ? "Copy image"
              : action == Action.COPY_TEXT ? "Copy text" : "Save PNG…");
      form.addView(b);
      b.setOnClickListener(
          v -> {
            float[] bounds = new float[4];
            for (int i = 0; i < 4; i++) {
              try {
                bounds[i] =
                    Float.parseFloat(fields[i].getText().toString().replace(',', '.')) / 100f;
              } catch (NumberFormatException e) {
                bounds[i] = Float.NaN;
              }
              if (!(bounds[i] >= 0 && bounds[i] <= 1)) {
                fields[i].setError("Enter 0 through 100");
                fields[i].requestFocus();
                return;
              }
            }
            if (bounds[0] >= bounds[2] || bounds[1] >= bounds[3]) {
              int i = bounds[0] >= bounds[2] ? 2 : 3;
              fields[i].setError("Enter a value beyond the starting edge");
              fields[i].requestFocus();
              return;
            }
            dialog.dismiss();
            selected.accept(action, bounds);
          });
    }
    dialog.show();
  }
}
