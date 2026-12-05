package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.text.TextUtils;
import android.view.View;
import android.widget.*;
import java.io.File;
import java.io.IOException;
import java.util.concurrent.Executor;
import java.util.function.Consumer;
import org.json.*;

/** The dialog reads only this book's saved queries, when the reader explicitly opens it. */
final class SavedSearches {
  private final Activity activity;
  private final Executor worker;
  private final File path;
  private final boolean pdf;
  private final int count;
  private final JSONObject current;
  private final Consumer<JSONObject> open;
  private final LinearLayout rows;
  private final TextView message;
  private final AlertDialog dialog;

  static JSONObject entry(
      String query, boolean regex, boolean matchCase, boolean whole, FindScope scope)
      throws JSONException {
    JSONObject options =
        new JSONObject().put("regex", regex).put("match_case", matchCase).put("whole_words", whole);
    JSONObject data =
        new JSONObject().put("query", regex ? query : query.trim()).put("options", options);
    return data.put(
        "scope",
        scope == null
            ? JSONObject.NULL
            : new JSONObject().put("start", scope.start).put("end", scope.end));
  }

  SavedSearches(
      Activity activity,
      Executor worker,
      String identity,
      boolean pdf,
      int count,
      JSONObject current,
      Consumer<JSONObject> open) {
    this.activity = activity;
    this.worker = worker;
    this.pdf = pdf;
    this.count = count;
    this.current = current;
    this.open = open;
    path =
        new File(
            new File(activity.getNoBackupFilesDir(), "saved-searches"),
            Positions.hash(identity) + ".json");
    int pad = Math.round(18 * activity.getResources().getDisplayMetrics().density);
    ScrollView scroll = new ScrollView(activity);
    LinearLayout form = new LinearLayout(activity);
    form.setPadding(pad, 0, pad, 0);
    form.setOrientation(LinearLayout.VERTICAL);
    scroll.addView(form);
    if (!current.optString("query").trim().isEmpty()) {
      TextView query = new TextView(activity);
      query.setText(current.optString("query"));
      query.setMaxLines(2);
      query.setEllipsize(TextUtils.TruncateAt.END);
      form.addView(query);
    }
    message = new TextView(activity);
    message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    form.addView(message);
    rows = new LinearLayout(activity);
    rows.setOrientation(LinearLayout.VERTICAL);
    form.addView(rows);
    dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Saved searches")
            .setView(scroll)
            .setPositiveButton("Save current search", null)
            .setNegativeButton("Back to Find", null)
            .show();
    Button save = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
    if (current.optString("query").trim().isEmpty()) save.setVisibility(View.GONE);
    save.setOnClickListener(v -> load(1, current));
    load(0, null);
  }

  private boolean matchesCurrent(JSONObject item) throws JSONException {
    JSONObject a = item.getJSONObject("options"), b = current.getJSONObject("options");
    JSONObject s = item.optJSONObject("scope"), c = current.optJSONObject("scope");
    return item.getString("query").equals(current.getString("query"))
        && a.getBoolean("regex") == b.getBoolean("regex")
        && a.getBoolean("match_case") == b.getBoolean("match_case")
        && a.getBoolean("whole_words") == b.getBoolean("whole_words")
        && (s == null
            ? c == null
            : c != null
                && s.getInt("start") == c.getInt("start")
                && s.getInt("end") == c.getInt("end"));
  }

  private void load(int action, JSONObject item) {
    Button save = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
    save.setEnabled(false);
    rows.setVisibility(View.GONE);
    message.setText("Reading saved searches…");
    message.setVisibility(View.VISIBLE);
    worker.execute(
        () -> {
          try {
            JSONArray entries =
                new JSONArray(
                    Native.savedSearches(
                        path.getAbsolutePath(), action, item == null ? "" : item.toString(), pdf));
            activity.runOnUiThread(
                () -> {
                  if (!dialog.isShowing() || activity.isDestroyed()) return;
                  try {
                    render(entries);
                  } catch (JSONException e) {
                    message.setText(e.getMessage());
                  }
                });
          } catch (IOException | JSONException e) {
            activity.runOnUiThread(
                () -> {
                  if (!dialog.isShowing()) return;
                  message.setText(e.getMessage());
                  message.setVisibility(View.VISIBLE);
                  rows.setVisibility(View.VISIBLE);
                  save.setEnabled(true);
                });
          }
        });
  }

  private void render(JSONArray entries) throws JSONException {
    rows.removeAllViews();
    rows.setVisibility(View.VISIBLE);
    message.setText(entries.length() == 0 ? "No saved searches for this book." : "");
    message.setVisibility(entries.length() == 0 ? View.VISIBLE : View.GONE);
    boolean present = false;
    for (int i = 0; i < entries.length(); i++) {
      JSONObject row = entries.getJSONObject(i), item = row.getJSONObject("entry");
      present |= matchesCurrent(item);
      LinearLayout actions = new LinearLayout(activity);
      rows.addView(actions);
      Button select = new Button(activity);
      select.setAllCaps(false);
      select.setText(item.getString("query"));
      select.setMaxLines(2);
      select.setEllipsize(TextUtils.TruncateAt.END);
      actions.addView(select, new LinearLayout.LayoutParams(0, -2, 1));
      JSONObject area = item.optJSONObject("scope");
      boolean available =
          area == null
              || (area.getInt("start") >= 0
                  && area.getInt("start") < area.getInt("end")
                  && area.getInt("end") <= count);
      select.setEnabled(available);
      select.setOnClickListener(
          v -> {
            dialog.dismiss();
            open.accept(item);
          });
      Button remove = new Button(activity, null, android.R.attr.borderlessButtonStyle);
      remove.setAllCaps(false);
      remove.setText("Remove");
      remove.setContentDescription("Remove " + item.getString("query"));
      remove.setOnClickListener(v -> load(-1, item));
      actions.addView(remove);
      TextView context = new TextView(activity);
      context.setText(
          row.getString("description") + (available ? "" : " · Range exceeds the end of the book"));
      rows.addView(context);
    }
    Button save = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
    save.setEnabled(!present);
    save.setText(present ? "Current search saved" : "Save current search");
  }
}
