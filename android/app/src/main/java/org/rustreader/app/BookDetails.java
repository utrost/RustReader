package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.graphics.Color;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.widget.*;
import java.util.ArrayList;
import java.util.Locale;
import org.json.JSONArray;

final class BookDetails {
  static String title(JSONArray fields, String fallback) {
    for (int i = 0; fields != null && i < fields.length(); i++) {
      JSONArray pair = fields.optJSONArray(i);
      if (pair != null
          && "title".equalsIgnoreCase(pair.optString(0))
          && !pair.optString(1).trim().isEmpty()) return pair.optString(1);
    }
    return fallback;
  }

  private static void populate(ArrayList<String[]> values, String file, JSONArray fields) {
    values.clear();
    for (int i = 0; i < fields.length(); i++) {
      JSONArray pair = fields.optJSONArray(i);
      if (pair != null) values.add(new String[] {pair.optString(0), pair.optString(1)});
    }
    values.add(new String[] {"File", file});
  }

  static java.util.function.Consumer<JSONArray> show(
      Activity activity,
      String file,
      JSONArray fields,
      String loadingMessage,
      Runnable saveMetadata,
      Runnable editMetadata,
      Runnable inspect) {
    return dialog(
        activity,
        "Book details",
        file,
        fields,
        loadingMessage,
        saveMetadata,
        editMetadata,
        inspect);
  }

  static void inspect(
      Activity activity,
      String file,
      android.net.Uri uri,
      int format,
      java.util.concurrent.Executor worker) {
    java.util.function.Consumer<JSONArray> update =
        dialog(
            activity,
            "All embedded fields",
            file,
            new JSONArray(),
            "Reading embedded metadata…",
            null,
            null,
            null);
    worker.execute(
        () -> {
          JSONArray rows;
          try (android.os.ParcelFileDescriptor fd = DocumentAccess.open(activity, uri)) {
            String library =
                new java.io.File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so")
                    .getAbsolutePath();
            rows = new JSONArray(Native.embeddedFields(fd.getFd(), format, library));
          } catch (Exception error) {
            rows = new JSONArray().put(new JSONArray().put("Metadata error").put(error.toString()));
          }
          JSONArray result = rows;
          activity.runOnUiThread(() -> update.accept(result));
        });
  }

  private static java.util.function.Consumer<JSONArray> dialog(
      Activity activity,
      String heading,
      String file,
      JSONArray fields,
      String loadingMessage,
      Runnable saveMetadata,
      Runnable editMetadata,
      Runnable inspect) {
    ArrayList<String[]> values = new ArrayList<>();
    populate(values, file, fields);
    LinearLayout body = new LinearLayout(activity);
    body.setOrientation(LinearLayout.VERTICAL);
    body.setFocusableInTouchMode(true);
    int margin = dp(activity, 16);
    body.setPadding(margin, 0, margin, 0);
    if (inspect != null) {
      Button all = new Button(activity);
      all.setText("All embedded fields");
      all.setOnClickListener(v -> inspect.run());
      body.addView(all);
    }
    FieldList data = new FieldList(activity, values);
    TextView progress = new TextView(activity);
    boolean loading = loadingMessage != null;
    progress.setText(loadingMessage);
    if (loading) body.addView(progress);
    EditText filter = new EditText(activity);
    if (values.size() > 6 || loading) {
      filter.setSingleLine(true);
      filter.setHint("Filter fields");
      body.addView(filter);
      filter.addTextChangedListener(
          new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

            public void afterTextChanged(Editable s) {}

            public void onTextChanged(CharSequence s, int start, int before, int count) {
              data.filter(s.toString());
            }
          });
    }
    ListView list = new ListView(activity);
    list.setDivider(null);
    list.setAdapter(data);
    body.addView(list, new LinearLayout.LayoutParams(-1, 0, 1));
    AlertDialog.Builder builder =
        new AlertDialog.Builder(activity)
            .setTitle(heading)
            .setView(body)
            .setNegativeButton("Close", null);
    if (saveMetadata != null)
      builder.setNeutralButton("Save metadata JSON", (d, w) -> saveMetadata.run());
    if (editMetadata != null)
      builder.setPositiveButton("Edit metadata…", (d, w) -> editMetadata.run());
    AlertDialog dialog = builder.create();
    dialog.show();
    Window window = dialog.getWindow();
    window.setSoftInputMode(
        WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN
            | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
    int width = activity.getResources().getDisplayMetrics().widthPixels;
    if (activity.getResources().getConfiguration().screenWidthDp >= 600) {
      window.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
      window.setDimAmount(.12f);
      window.setLayout(
          Math.min(dp(activity, 460), width / 2), WindowManager.LayoutParams.MATCH_PARENT);
    } else {
      window.setLayout(width - dp(activity, 24), WindowManager.LayoutParams.MATCH_PARENT);
    }
    return updated -> {
      if (!dialog.isShowing()) return;
      populate(values, file, updated);
      progress.setVisibility(View.GONE);
      filter.setVisibility(loading || values.size() > 6 ? View.VISIBLE : View.GONE);
      data.filter(filter.getText().toString());
    };
  }

  private static int dp(Context context, int size) {
    return Math.round(context.getResources().getDisplayMetrics().density * size);
  }

  private static final class FieldList extends BaseAdapter {
    final Context context;
    final ArrayList<String[]> all, visible = new ArrayList<>();

    FieldList(Context context, ArrayList<String[]> all) {
      this.context = context;
      this.all = all;
      visible.addAll(all);
    }

    void filter(String query) {
      query = query.trim().toLowerCase(Locale.ROOT);
      visible.clear();
      for (String[] pair : all) {
        if (pair[0].toLowerCase(Locale.ROOT).contains(query)
            || pair[1].toLowerCase(Locale.ROOT).contains(query)) visible.add(pair);
      }
      notifyDataSetChanged();
    }

    @Override
    public int getCount() {
      return visible.size();
    }

    @Override
    public String[] getItem(int i) {
      return visible.get(i);
    }

    @Override
    public long getItemId(int i) {
      return i;
    }

    @Override
    public boolean isEnabled(int i) {
      return false;
    }

    @Override
    public View getView(int i, View recycled, ViewGroup parent) {
      LinearLayout row = (LinearLayout) recycled;
      if (row == null) {
        row = new LinearLayout(context);
        row.setOrientation(LinearLayout.VERTICAL);
        row.setPadding(0, dp(context, 6), 0, dp(context, 6));
        TextView label = new TextView(context);
        label.setTextSize(13);
        label.setTextColor(Color.DKGRAY);
        row.addView(label);
        TextView text = new TextView(context);
        text.setTextColor(Color.BLACK);
        text.setTextSize(17);
        text.setTextIsSelectable(true);
        row.addView(text);
      }
      String[] field = getItem(i);
      ((TextView) row.getChildAt(0)).setText(field[0]);
      ((TextView) row.getChildAt(1)).setText(field[1]);
      return row;
    }
  }

  private BookDetails() {}
}
