package org.rustreader.app;

import android.app.*;
import android.text.InputType;
import android.view.View;
import android.widget.*;
import java.util.Locale;

final class PdfRegion {
  enum Action {
    COPY_IMAGE,
    FIGURE,
    COPY_TEXT,
    SAVE
  }

  interface Selected {
    void accept(Action action, float[] bounds, int edge);
  }

  static java.util.function.Consumer<float[]> show(
      Activity activity,
      int page,
      float[] initial,
      android.graphics.Bitmap image,
      Runnable draw,
      Selected selected) {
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
    if (image != null) {
      RegionPreview preview =
          new RegionPreview(
              activity,
              image,
              initial,
              bounds -> {
                for (int i = 0; i < fields.length; i++)
                  fields[i].setText(String.format(Locale.ROOT, "%.2f", bounds[i] * 100));
              });
      int height =
          Math.min(
              Math.round(320 * activity.getResources().getDisplayMetrics().density),
              Math.round(activity.getResources().getDisplayMetrics().heightPixels * 0.30f));
      form.addView(preview, 0, new LinearLayout.LayoutParams(-1, height));
      TextView guidance = new TextView(activity);
      guidance.setText("Drag to select. Move the center handle or resize from an edge.");
      form.addView(guidance, 1);
      android.text.TextWatcher watcher =
          new android.text.TextWatcher() {
            public void beforeTextChanged(CharSequence value, int start, int count, int after) {}

            public void onTextChanged(CharSequence value, int start, int before, int count) {
              float[] bounds = read(fields);
              preview.bounds(invalid(bounds) < 0 ? bounds : null);
            }

            public void afterTextChanged(android.text.Editable value) {}
          };
      for (EditText field : fields) field.addTextChangedListener(watcher);
    }
    int[] edges = {1024, 2048, 4096};
    android.content.SharedPreferences prefs = Positions.app(activity);
    int prior = prefs.getInt("crop-detail", 2048);
    int[] resolution = {prior == 4096 ? 2 : prior == 1024 ? 0 : 1};
    float[] points = new float[2];
    TextView output = new TextView(activity);
    Runnable measure =
        () -> {
          float[] b = read(fields);
          if (points[0] <= 0 || points[1] <= 0 || invalid(b) >= 0) {
            output.setVisibility(View.GONE);
            return;
          }
          int edge = edges[resolution[0]];
          double longest = Math.max(points[0], points[1]);
          int w = (int) Math.max(1, Math.round(points[0] / longest * edge)),
              h = (int) Math.max(1, Math.round(points[1] / longest * edge));
          int width = (int) Math.ceil(b[2] * w) - (int) Math.floor(b[0] * w);
          int height = (int) Math.ceil(b[3] * h) - (int) Math.floor(b[1] * h);
          output.setText(width + " × " + height + " px");
          output.setVisibility(View.VISIBLE);
        };
    for (EditText field : fields) MetadataEditor.watch(field, measure);
    measure.run();
    Button detail = new Button(activity);
    detail.setAllCaps(false);
    detail.setText("Image detail · " + edges[resolution[0]] + " px page");
    form.addView(detail);
    form.addView(output);
    detail.setOnClickListener(
        v ->
            new AlertDialog.Builder(activity)
                .setTitle("Image detail")
                .setSingleChoiceItems(
                    new String[] {"1024 px page", "2048 px page", "4096 px page"},
                    resolution[0],
                    (choice, index) -> {
                      resolution[0] = index;
                      prefs.edit().putInt("crop-detail", edges[index]).apply();
                      measure.run();
                      detail.setText("Image detail · " + edges[index] + " px page");
                      choice.dismiss();
                    })
                .setNegativeButton("Cancel", null)
                .show());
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
              : action == Action.FIGURE
                  ? "Copy figure with source…"
                  : action == Action.COPY_TEXT ? "Copy text" : "Save PNG…");
      form.addView(b);
      b.setOnClickListener(
          v -> {
            float[] bounds = read(fields);
            int i = invalid(bounds);
            if (i >= 0) {
              fields[i].setError(
                  bounds[i] >= 0 && bounds[i] <= 1
                      ? "Enter a value beyond the starting edge"
                      : "Enter 0 through 100");
              fields[i].requestFocus();
              return;
            }
            dialog.dismiss();
            selected.accept(action, bounds, edges[resolution[0]]);
          });
    }
    dialog.show();
    return dimensions -> {
      if (dialog.isShowing()) {
        System.arraycopy(dimensions, 0, points, 0, 2);
        measure.run();
      }
    };
  }

  private static float[] read(EditText[] fields) {
    float[] bounds = new float[fields.length];
    for (int i = 0; i < fields.length; i++) {
      try {
        bounds[i] = Float.parseFloat(fields[i].getText().toString().replace(',', '.')) / 100f;
      } catch (NumberFormatException e) {
        bounds[i] = Float.NaN;
      }
    }
    return bounds;
  }

  private static int invalid(float[] area) {
    for (int i = 0; i < area.length; i++) if (!(area[i] >= 0 && area[i] <= 1)) return i;
    if (area[0] >= area[2]) return 2;
    if (area[1] >= area[3]) return 3;
    return -1;
  }
}
