package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.widget.ArrayAdapter;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import java.io.IOException;
import java.util.ArrayList;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BooleanSupplier;
import org.json.*;

// Read one page or chapter at a time on the document's worker. A result can be
// opened as soon as it arrives, even if the remaining text takes minutes to scan.
final class BookSearch {
  interface Document {
    long handle() throws IOException;
  }

  interface Selection {
    void open(int section, int start, int end);
  }

  private static final int BATCH_SIZE = 200;

  static void prompt(
      Activity activity,
      Executor worker,
      String title,
      String unit,
      int count,
      int first,
      BooleanSupplier current,
      boolean pdf,
      Document source,
      Selection selection) {
    EditText term = new EditText(activity);
    term.setSingleLine(true);
    term.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
    CheckBox regex = new CheckBox(activity);
    regex.setText("Regular expression");
    LinearLayout fields = new LinearLayout(activity);
    fields.setOrientation(LinearLayout.VERTICAL);
    fields.addView(term);
    fields.addView(regex);
    AlertDialog prompt =
        new AlertDialog.Builder(activity)
            .setTitle(title)
            .setView(fields)
            .setPositiveButton("Search", null)
            .setNegativeButton("Cancel", null)
            .create();
    prompt.setOnShowListener(
        d -> {
          Runnable submit =
              () -> {
                String query = term.getText().toString();
                if (!regex.isChecked()) query = query.trim();
                if (!query.isEmpty() && current.getAsBoolean()) {
                  try {
                    Native.checkSearch(query, regex.isChecked());
                  } catch (IOException e) {
                    term.setError(e.getMessage());
                    term.requestFocus();
                    return;
                  }
                  prompt.dismiss();
                  results(
                      activity,
                      worker,
                      query,
                      unit,
                      count,
                      first,
                      current,
                      pdf,
                      source,
                      selection,
                      regex.isChecked());
                }
              };
          prompt.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> submit.run());
          term.setOnEditorActionListener(
              (v, action, event) -> {
                if (action == android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH
                    || (event != null
                        && event.getKeyCode() == android.view.KeyEvent.KEYCODE_ENTER
                        && event.getAction() == android.view.KeyEvent.ACTION_DOWN)) {
                  submit.run();
                  return true;
                }
                return false;
              });
          term.requestFocus();
        });
    prompt
        .getWindow()
        .setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
    prompt.show();
  }

  private static void results(
      Activity activity,
      Executor worker,
      String query,
      String unit,
      int count,
      int first,
      BooleanSupplier current,
      boolean pdf,
      Document source,
      Selection selection,
      boolean regex) {
    AtomicBoolean closed = new AtomicBoolean();
    BooleanSupplier active = () -> !closed.get() && current.getAsBoolean();
    ArrayList<int[]> locations = new ArrayList<>();
    ArrayAdapter<String> rows = new ArrayAdapter<>(activity, android.R.layout.simple_list_item_1);
    ListView list = new ListView(activity);
    list.setAdapter(rows);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Searching…")
            .setView(list)
            .setPositiveButton("More results", null)
            .setNegativeButton("Close", null)
            .create();
    dialog.setOnDismissListener(d -> closed.set(true));
    list.setOnItemClickListener(
        (parent, view, index, id) -> {
          int[] hit = locations.get(index);
          dialog.dismiss();
          if (current.getAsBoolean()) selection.open(hit[0], hit[1], hit[2]);
        });
    dialog.show();
    android.widget.Button more = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
    more.setVisibility(android.view.View.GONE);
    class Scan implements Runnable {
      int scanned, found, skipped, from, units;

      @Override
      public void run() {
        int begin = found;
        while (active.getAsBoolean() && scanned < count && found - begin < BATCH_SIZE) {
          int section = (int) (((long) first + scanned) % count);
          ArrayList<String> batch = new ArrayList<>();
          ArrayList<int[]> targets = new ArrayList<>();
          try {
            JSONArray result =
                new JSONArray(
                    Native.searchBatch(
                        source.handle(),
                        pdf,
                        section,
                        query,
                        regex,
                        from,
                        units,
                        BATCH_SIZE - (found - begin)));
            from = result.getInt(0);
            units = result.getInt(1);
            JSONArray hits = result.getJSONArray(2);
            for (int i = 0; i < hits.length(); i++) {
              JSONArray hit = hits.getJSONArray(i);
              batch.add(unit + " " + (section + 1) + " · " + hit.getString(2));
              targets.add(new int[] {section, hit.getInt(0), hit.getInt(1)});
            }
            found += batch.size();
          } catch (IOException | JSONException e) {
            skipped++;
            from = -1;
          }
          if (from < 0) {
            scanned++;
            from = 0;
            units = 0;
          }
          if (!batch.isEmpty())
            activity.runOnUiThread(
                () -> {
                  if (!active.getAsBoolean()) return;
                  boolean firstNew = begin > 0 && locations.size() == begin;
                  locations.addAll(targets);
                  rows.addAll(batch);
                  if (firstNew) list.setSelection(begin);
                });
        }
        boolean paused = scanned < count;
        String result = found == 0 ? "No matches" : found + (found == 1 ? " match" : " matches");
        if (paused) result += " so far";
        String summary = skipped == 0 ? result : result + " · " + skipped + " unreadable";
        activity.runOnUiThread(
            () -> {
              if (!active.getAsBoolean()) return;
              dialog.setTitle(summary);
              more.setVisibility(paused ? android.view.View.VISIBLE : android.view.View.GONE);
            });
      }
    }
    Scan scan = new Scan();
    more.setOnClickListener(
        v -> {
          more.setVisibility(android.view.View.GONE);
          dialog.setTitle("Searching…");
          worker.execute(scan);
        });
    worker.execute(scan);
  }

  private BookSearch() {}
}
