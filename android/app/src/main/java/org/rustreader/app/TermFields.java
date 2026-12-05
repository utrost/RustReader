package org.rustreader.app;

import android.content.Context;
import android.view.View;
import android.widget.*;
import java.util.ArrayList;
import org.json.*;

/** One row per original DC occurrence, including repeated values and commas inside a subject. */
final class TermFields {
  private static final class Entry {
    final Integer source;
    String value;

    Entry(Integer source, String value) {
      this.source = source;
      this.value = value;
    }
  }

  private final Context context;
  private final LinearLayout rows;
  private final Button toggle;
  private final String label, singular;
  private final ArrayList<Entry> entries = new ArrayList<>();
  private final JSONArray original;
  private boolean expanded;
  private Runnable changed = () -> {};

  TermFields(LinearLayout form, String label, String singular, JSONArray original) {
    this.context = form.getContext();
    this.label = label;
    this.singular = singular;
    this.original = original;
    if (original != null) {
      for (int i = 0; i < original.length(); i++) {
        JSONObject term = original.optJSONObject(i);
        entries.add(new Entry(i, term.optString("value")));
      }
    }
    toggle = new Button(context);
    toggle.setAllCaps(false);
    form.addView(toggle);
    rows = new LinearLayout(context);
    rows.setOrientation(LinearLayout.VERTICAL);
    form.addView(rows);
    toggle.setOnClickListener(
        v -> {
          expanded = !expanded;
          draw(null);
        });
    draw(null);
  }

  void onChange(Runnable change) {
    changed = change;
  }

  private void draw(Entry focus) {
    toggle.setText(label + " (" + entries.size() + ")");
    rows.removeAllViews();
    rows.setVisibility(expanded ? View.VISIBLE : View.GONE);
    if (!expanded) return;
    int index = 0;
    for (Entry entry : entries) {
      String caption = singular + " " + (++index);
      TextView label = new TextView(context);
      label.setText(caption);
      rows.addView(label);
      LinearLayout row = new LinearLayout(context);
      rows.addView(row);
      EditText field = new EditText(context);
      field.setSingleLine(true);
      field.setText(entry.value);
      field.setId(View.generateViewId());
      label.setLabelFor(field.getId());
      row.addView(field, new LinearLayout.LayoutParams(0, -2, 1));
      MetadataEditor.watch(
          field,
          () -> {
            entry.value = field.getText().toString();
            changed.run();
          });
      Button remove = new Button(context);
      remove.setText("Remove");
      remove.setContentDescription("Remove " + caption);
      row.addView(remove);
      remove.setOnClickListener(
          v -> {
            entries.remove(entry);
            draw(null);
            changed.run();
          });
      if (focus == entry) field.post(field::requestFocus);
    }
    Button add = new Button(context);
    add.setText("Add " + singular.toLowerCase(java.util.Locale.ROOT));
    rows.addView(add);
    add.setOnClickListener(
        v -> {
          Entry entry = new Entry(null, "");
          entries.add(entry);
          draw(entry);
          changed.run();
        });
  }

  boolean changed() {
    if (entries.size() != (original == null ? 0 : original.length())) return true;
    for (int i = 0; i < entries.size(); i++) {
      Entry e = entries.get(i);
      if (e.source == null
          || e.source != i
          || !e.value.equals(original.optJSONObject(i).optString("value"))) return true;
    }
    return false;
  }

  JSONArray encode() throws JSONException {
    JSONArray array = new JSONArray();
    for (Entry e : entries)
      array.put(
          new JSONObject()
              .put("source", e.source == null ? JSONObject.NULL : e.source)
              .put("value", e.value));
    return array;
  }
}
