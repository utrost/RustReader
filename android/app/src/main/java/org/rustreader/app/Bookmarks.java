package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.widget.*;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.function.Consumer;
import org.json.*;

// Each mark has its own preference key so two open windows can add independently.
final class Bookmarks {
  private final Activity activity;

  private static String pageLabel(JSONArray place) {
    int first = place.optInt(0) + 1;
    return place.optJSONArray(2) == null ? "Page " + first : "Pages " + first + "–" + (first + 1);
  }

  private final SharedPreferences store;
  private final Runnable changed;
  private final ExecutorService worker;
  private final SharedPreferences.OnSharedPreferenceChangeListener observer;
  private List<Entry> cached = java.util.Collections.emptyList();
  private int revision;
  private boolean loading, loaded, closed;
  private Runnable afterLoad;

  Bookmarks(Activity activity, String identity, ExecutorService worker, Runnable changed) {
    this.activity = activity;
    this.changed = changed;
    this.worker = worker;
    store =
        activity.getSharedPreferences("marks-" + Positions.hash(identity), Activity.MODE_PRIVATE);
    observer =
        (prefs, key) -> {
          revision++;
          loaded = false;
          refresh();
        };
    store.registerOnSharedPreferenceChangeListener(observer);
  }

  static final class Entry {
    final String key, name, quote, note;
    final JSONArray place;

    Entry(String key, String name, JSONArray place, String quote, String note) {
      this.key = key;
      this.name = name;
      this.place = place;
      this.quote = quote;
      this.note = note;
    }

    boolean annotated() {
      return !quote.isEmpty() || !note.isEmpty();
    }
  }

  List<Entry> entries() {
    return cached;
  }

  void close() {
    closed = true;
    afterLoad = null;
    store.unregisterOnSharedPreferenceChangeListener(observer);
  }

  void refresh() {
    if (closed || loaded || loading) return;
    loading = true;
    int requested = revision;
    worker.execute(
        () -> {
          ArrayList<Entry> records = read();
          activity.runOnUiThread(
              () -> {
                if (closed) return;
                loading = false;
                if (requested != revision) {
                  refresh();
                  return;
                }
                cached = records;
                loaded = true;
                changed.run();
                Runnable next = afterLoad;
                afterLoad = null;
                if (next != null && !activity.isFinishing() && !activity.isDestroyed()) next.run();
              });
        });
  }

  private ArrayList<Entry> read() {
    ArrayList<Entry> entries = new ArrayList<>();
    for (Map.Entry<String, ?> pair : store.getAll().entrySet()) {
      try {
        JSONArray value = new JSONArray((String) pair.getValue());
        entries.add(
            new Entry(
                pair.getKey(),
                value.getString(0),
                value.getJSONArray(1),
                value.optString(2),
                value.optString(3)));
      } catch (JSONException e) {
        android.util.Log.w("RustReader", "Unreadable bookmark record");
      }
    }
    entries.sort(Comparator.comparing(e -> e.name));
    return entries;
  }

  void show(boolean notes, Runnable add, Consumer<JSONArray> visit, Runnable export) {
    if (!loaded) {
      afterLoad = () -> show(notes, add, visit, export);
      refresh();
      return;
    }
    ArrayList<Entry> entries = new ArrayList<>(cached);
    entries.removeIf(e -> notes ? !e.annotated() : !e.quote.isEmpty());
    ArrayList<Map<String, String>> rows = new ArrayList<>();
    for (Entry entry : entries) {
      Map<String, String> row = new HashMap<>();
      row.put("name", entry.name);
      String reference =
          entry.place.opt(0) instanceof Number
              ? pageLabel(entry.place)
              : entry.place.optString(3, entry.place.optString(0));
      if (notes && !entry.note.isEmpty()) reference += " · " + entry.note;
      row.put("reference", reference);
      rows.add(row);
    }
    SimpleAdapter adapter =
        new SimpleAdapter(
            activity,
            rows,
            android.R.layout.simple_list_item_2,
            new String[] {"name", "reference"},
            new int[] {android.R.id.text1, android.R.id.text2});
    AlertDialog.Builder list =
        new AlertDialog.Builder(activity)
            .setTitle(notes ? "Notes & highlights" : "Bookmarks")
            .setPositiveButton("Add here", (d, w) -> add.run());
    if (notes && !entries.isEmpty()) list.setNegativeButton("Export", (d, w) -> export.run());
    else list.setNegativeButton("Close", null);
    if (entries.isEmpty())
      list.setMessage(
          notes ? "No notes or highlights in this book yet." : "No bookmarks in this book yet.");
    else {
      list.setAdapter(adapter, (d, i) -> visit.accept(entries.get(i).place));
      list.setNeutralButton(
          "Edit",
          (d, w) ->
              new AlertDialog.Builder(activity)
                  .setTitle(notes ? "Edit note" : "Edit bookmark")
                  .setAdapter(adapter, (dialog, i) -> edit(entries.get(i), notes))
                  .show());
    }
    list.show();
  }

  void add(String name, JSONArray place, boolean note) {
    edit(new Entry(null, name, place, "", ""), note);
  }

  void selection(JSONArray place, String quote, boolean note) {
    int end = quote.offsetByCodePoints(0, Math.min(55, quote.codePointCount(0, quote.length())));
    String name = quote.substring(0, end).split("\\n", 2)[0].trim();
    Entry entry = new Entry(null, name.isEmpty() ? "Highlight" : name, place, quote, "");
    if (note) edit(entry, true);
    else save(entry, entry.name, "");
  }

  private void save(Entry entry, String name, String note) {
    String id = entry.key == null ? UUID.randomUUID().toString() : entry.key;
    String value = new JSONArray().put(name).put(entry.place).put(entry.quote).put(note).toString();
    String kind = !note.isEmpty() ? "Note" : entry.quote.isEmpty() ? "Bookmark" : "Highlight";
    persist(store.edit().putString(id, value), kind + " saved");
  }

  private void persist(SharedPreferences.Editor editor, String confirmation) {
    // Acknowledge only after the record can be reopened by a new reader process.
    worker.execute(
        () -> {
          boolean saved = editor.commit();
          activity.runOnUiThread(
              () -> {
                if (!closed && !activity.isFinishing() && !activity.isDestroyed())
                  Toast.makeText(
                          activity,
                          saved ? confirmation : "Could not save your change",
                          Toast.LENGTH_SHORT)
                      .show();
              });
        });
  }

  private void edit(Entry entry, boolean noteFirst) {
    LinearLayout fields = new LinearLayout(activity);
    fields.setOrientation(LinearLayout.VERTICAL);
    int pad = Math.round(16 * activity.getResources().getDisplayMetrics().density);
    fields.setPadding(pad, 0, pad, 0);
    EditText input = new EditText(activity);
    input.setSingleLine();
    input.setHint("Bookmark name");
    input.setText(entry.name);
    input.setSelectAllOnFocus(true);
    fields.addView(input);
    if (!entry.quote.isEmpty()) {
      TextView quote = new TextView(activity);
      quote.setText(entry.quote);
      quote.setMaxLines(3);
      fields.addView(quote);
    }
    EditText note = new EditText(activity);
    boolean noteRequired = noteFirst && entry.quote.isEmpty();
    note.setHint(noteRequired ? "Note" : "Note (optional)");
    note.setText(entry.note);
    note.setMaxLines(5);
    fields.addView(note);
    AlertDialog.Builder builder =
        new AlertDialog.Builder(activity)
            .setTitle(
                noteFirst
                    ? (entry.key == null ? "Add note" : "Edit note")
                    : (entry.key == null ? "Add bookmark" : "Edit bookmark"))
            .setView(fields)
            .setPositiveButton("Save", null)
            .setNegativeButton("Cancel", null);
    if (entry.key != null)
      builder.setNeutralButton(
          "Remove",
          (d, w) -> {
            persist(store.edit().remove(entry.key), "Removed");
          });
    AlertDialog dialog = builder.show();
    (noteFirst ? note : input).requestFocus();
    dialog
        .getButton(AlertDialog.BUTTON_POSITIVE)
        .setOnClickListener(
            v -> {
              String name = input.getText().toString().trim();
              if (name.isEmpty()) {
                input.setError("Enter a name");
                return;
              }
              if (noteRequired && note.getText().toString().trim().isEmpty()) {
                note.setError("Enter a note");
                return;
              }
              save(entry, name, note.getText().toString().trim());
              dialog.dismiss();
            });
  }

  String markdown(String filename, JSONArray fields, JSONArray chapters) {
    String title = filename;
    ArrayList<String> authors = new ArrayList<>();
    for (int i = 0; fields != null && i < fields.length(); i++) {
      JSONArray pair = fields.optJSONArray(i);
      if (pair == null) continue;
      String key = pair.optString(0);
      if (key.equalsIgnoreCase("title") && title.equals(filename)) title = pair.optString(1);
      if (key.equalsIgnoreCase("creator")
          || key.equalsIgnoreCase("author")
          || key.equalsIgnoreCase("writer")) authors.add(pair.optString(1));
    }
    StringBuilder out = new StringBuilder("# ").append(title.replace('\n', ' ')).append("\n\n");
    for (String author : authors) out.append(author).append("\n\n");
    HashMap<String, Integer> order = new HashMap<>();
    if (chapters != null) {
      for (int i = 0; i < chapters.length(); i++)
        order.put(chapters.optJSONArray(i).optString(0), i);
    }
    ArrayList<Entry> records = new ArrayList<>(cached);
    records.sort(
        Comparator.comparingInt(
                (Entry e) ->
                    chapters == null
                        ? e.place.optInt(0)
                        : order.getOrDefault(e.place.optString(0), Integer.MAX_VALUE))
            .thenComparingInt(e -> chapters == null ? 0 : e.place.optInt(1)));
    for (Entry entry : records) {
      if (!entry.annotated()) continue;
      JSONArray p = entry.place;
      out.append("## ").append(entry.name.replace('\n', ' ')).append("\n\n");
      if (chapters == null) out.append(pageLabel(p));
      else if (!p.optString(3).isEmpty()) {
        out.append(p.optString(3));
        if (p.optInt(2, -1) < 0) out.append(" (Text offset ").append(p.optInt(1)).append(')');
      } else {
        String spine = p.optString(0), chapter = spine;
        for (int i = 0; i < chapters.length(); i++) {
          JSONArray c = chapters.optJSONArray(i);
          if (c.optString(0).equals(spine)) {
            chapter = c.optString(1);
            break;
          }
        }
        out.append(chapter);
        if (p.optInt(2, -1) >= 0) out.append(" · Illustration ").append(1 + p.optInt(2));
        else out.append(" · Text offset ").append(p.optInt(1));
      }
      out.append("\n\n");
      if (!entry.quote.isEmpty())
        out.append("> ").append(entry.quote.replace("\n", "\n> ")).append("\n\n");
      if (!entry.note.isEmpty()) out.append(entry.note).append("\n\n");
    }
    return out.toString();
  }
}
