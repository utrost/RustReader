package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.Editable;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.TextWatcher;
import android.text.style.StyleSpan;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.*;
import java.io.IOException;
import java.util.ArrayList;
import java.util.concurrent.Executor;
import java.util.function.BooleanSupplier;
import org.json.*;

// One instance belongs to one open document. Closing Find keeps its query, results and cursor.
final class BookSearch {
  interface Document {
    long handle() throws IOException;
  }

  interface Selection {
    void open(int section, int start, int end, int nextEnd);
  }

  interface Recognition {
    void open(int firstPage, int lastPage, int count, boolean includeEmbedded);
  }

  private final Recognition recognition;

  BookSearch() {
    this(null);
  }

  BookSearch(Recognition recognition) {
    this.recognition = recognition;
  }

  private static final int BATCH_SIZE = 200;
  private FindScope scope;
  private String draft = "";
  private boolean regex, matchCase, wholeWords;

  private int flags() {
    return (regex ? 1 : 0) | (matchCase ? 2 : 0) | (wholeWords ? 4 : 0);
  }

  private Results results;
  private Prompt showing;
  private volatile int visit;
  private int copyRequest;

  private static final class Hit {
    final int section, start, end, nextEnd;
    final SpannableString excerpt;

    Hit(int section, JSONArray data) throws JSONException {
      this.section = section;
      start = data.getInt(0);
      end = data.getInt(1);
      nextEnd = data.optInt(5, 0);
      excerpt = new SpannableString(data.getString(2));
      excerpt.setSpan(
          new StyleSpan(Typeface.BOLD),
          data.getInt(3),
          data.getInt(4),
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    }
  }

  private static int indexOf(java.util.List<Hit> hits, Hit wanted) {
    for (int i = 0; i < hits.size(); i++) {
      Hit hit = hits.get(i);
      if (hit.section == wanted.section && hit.start == wanted.start) return i;
    }
    return -1;
  }

  // Positions, results and adapter changes are committed together on the UI thread.
  private static final class Results {
    final String query;
    final int flags;
    final int origin;
    final FindScope area;
    final ArrayList<Hit> hits = new ArrayList<>();
    int missing, firstMissing = Integer.MAX_VALUE, lastMissing;
    int scanned, fromByte, utf16, skipped, limit = BATCH_SIZE, selected = -1;
    Hit location;

    Results(String query, int flags, int reading, FindScope area) {
      this.query = query;
      this.flags = flags;
      this.area = area;
      this.origin = area.origin(reading);
    }
  }

  private boolean fromSelection;

  boolean seed(Activity activity, String quote) {
    try {
      draft = Native.selectedPhrase(quote);
      regex = false;
      matchCase = false;
      wholeWords = false;
      scope = null;
      results = null;
      visit++;
      fromSelection = true;
      return true;
    } catch (IOException e) {
      Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
      return false;
    }
  }

  void invalidate() {
    visit++;
    results = null;
    if (showing != null) showing.submit();
  }

  void open(
      Activity activity,
      Executor worker,
      String filename,
      String identity,
      String unit,
      int count,
      int first,
      BooleanSupplier current,
      boolean pdf,
      Document source,
      Selection openHit,
      MatchNavigation navigation,
      int direction) {
    Selection selection =
        (section, start, end, nextEnd) -> {
          Results found = results;
          if (found == null) return;
          String matchCount =
              found.selected >= 0
                  ? (found.selected + 1)
                      + " of "
                      + found.hits.size()
                      + (found.scanned < found.area.size() ? "+" : "")
                  : "Results";
          navigation.showMatch(matchCount);
          openHit.open(section, start, end, nextEnd);
        };
    int token = ++visit;
    if (direction != 0 && results != null && !results.hits.isEmpty()) {
      step(results, activity, worker, current, pdf, source, selection, direction, token);
      return;
    }
    navigation.hide();
    if (showing != null) showing.dialog.dismiss();
    showing =
        new Prompt(
            activity, worker, filename, identity, unit, count, first, current, pdf, source,
            selection);
    showing.show(direction);
  }

  private void step(
      Results r,
      Activity activity,
      Executor worker,
      BooleanSupplier current,
      boolean pdf,
      Document source,
      Selection selection,
      int direction,
      int token) {
    boolean forward = direction > 0;
    int next = r.location == null ? (forward ? 0 : r.hits.size() - 1) : r.selected + direction;
    boolean indexed = r.location == null || r.selected >= 0;
    if (indexed && r.scanned == r.area.size()) next = Math.floorMod(next, r.hits.size());
    if (indexed
        && next >= 0
        && next < r.hits.size()
        && (r.location != null || forward || r.scanned == r.area.size())) {
      r.selected = next;
      r.location = r.hits.get(next);
      selection.open(r.location.section, r.location.start, r.location.end, r.location.nextEnd);
      return;
    }
    // A shortcut may move beyond the 200 rows loaded into Find. Read just far enough to
    // reach that occurrence, including a backward wrap at the start of the book.
    Hit location = r.location;
    int origin = location == null ? r.origin : location.section;
    int offset = location == null ? 0 : forward ? location.end : location.start;
    worker.execute(
        () -> {
          int unreadable = 0;
          for (int i = 0; i <= r.area.size(); i++) {
            if (visit != token || !current.getAsBoolean()) return;
            int section = r.area.step(origin, forward ? i : -(long) i);
            try {
              String row =
                  Native.neighborMatch(
                      source.handle(),
                      pdf,
                      section,
                      r.query,
                      r.flags,
                      i == 0 ? offset : -1,
                      forward,
                      section + 1 < r.area.end);
              if ("null".equals(row)) continue;
              Hit hit = new Hit(section, new JSONArray(row));
              activity.runOnUiThread(
                  () -> {
                    if (visit != token || results != r || !current.getAsBoolean()) return;
                    r.location = hit;
                    r.selected = indexOf(r.hits, hit);
                    selection.open(hit.section, hit.start, hit.end, hit.nextEnd);
                  });
              return;
            } catch (IOException | JSONException e) {
              unreadable++;
            }
          }
          final String reason =
              unreadable > 0 ? "Some sections could not be searched" : "No matches";
          activity.runOnUiThread(
              () -> {
                if (visit == token && current.getAsBoolean())
                  Toast.makeText(activity, reason, Toast.LENGTH_SHORT).show();
              });
        });
  }

  private final class Prompt {
    final Activity activity;
    final Executor worker;
    final String unit;
    final String filename;
    final int count, first;
    final BooleanSupplier current;
    final boolean pdf;
    final Document source;
    final Selection selection;
    final Handler handler = new Handler(Looper.getMainLooper());
    final EditText term;
    final Button clear;
    final CheckBox advanced;
    final TextView status;
    final Button ocrButton;
    final ListView list;
    final BaseAdapter rows;
    final AlertDialog dialog;
    final Runnable delayed = this::submit;
    volatile int generation;
    boolean scanning;
    long lastStatus;

    Prompt(
        Activity activity,
        Executor worker,
        String filename,
        String identity,
        String unit,
        int count,
        int first,
        BooleanSupplier current,
        boolean pdf,
        Document source,
        Selection selection) {
      this.activity = activity;
      this.worker = worker;
      this.unit = unit;
      this.filename = filename;
      this.count = count;
      this.first = first;
      this.current = current;
      this.pdf = pdf;
      this.source = source;
      this.selection = selection;
      LinearLayout fields = new LinearLayout(activity);
      fields.setOrientation(LinearLayout.VERTICAL);
      int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
      fields.setPadding(pad, 0, pad, 0);
      term = new EditText(activity);
      term.setSingleLine(true);
      term.setHint("Search this book");
      term.setImeOptions(EditorInfo.IME_ACTION_SEARCH | ReadingWindow.inlineImeFlags(activity));
      term.setText(draft);
      term.selectAll();
      LinearLayout queryLine = new LinearLayout(activity);
      queryLine.setGravity(android.view.Gravity.CENTER_VERTICAL);
      queryLine.addView(term, new LinearLayout.LayoutParams(0, -2, 1));
      clear = new Button(activity, null, android.R.attr.borderlessButtonStyle);
      clear.setText("×");
      clear.setTextSize(24);
      clear.setPadding(0, 0, 0, 0);
      clear.setContentDescription("Clear search");
      clear.setEnabled(!draft.isEmpty());
      int target = Math.round(48 * activity.getResources().getDisplayMetrics().density);
      queryLine.addView(clear, new LinearLayout.LayoutParams(target, target));
      clear.setOnClickListener(
          v -> {
            term.setText("");
            term.requestFocus();
            android.view.inputmethod.InputMethodManager keyboard =
                activity.getSystemService(android.view.inputmethod.InputMethodManager.class);
            if (keyboard != null)
              keyboard.showSoftInput(
                  term, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);
          });
      Button saved = new Button(activity, null, android.R.attr.borderlessButtonStyle);
      saved.setAllCaps(false);
      saved.setText("Saved");
      saved.setContentDescription("Saved searches");
      queryLine.addView(saved);
      fields.addView(queryLine);
      advanced = new CheckBox(activity);
      advanced.setText("Regular expression");
      advanced.setChecked(regex);

      status = new TextView(activity);
      status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
      boolean compact = ReadingWindow.shortDisplay(activity);
      LinearLayout options = new LinearLayout(activity);
      options.setGravity(android.view.Gravity.CENTER_VERTICAL);
      options.addView(advanced);
      Button filters = new Button(activity, null, android.R.attr.borderlessButtonStyle);
      filters.setAllCaps(false);
      labelOptions(filters);
      filters.setOnClickListener(v -> showOptions(filters));
      options.addView(filters);
      saved.setOnClickListener(
          v -> {
            try {
              JSONObject search = SavedSearches.entry(draft, regex, matchCase, wholeWords, scope);
              new SavedSearches(
                  activity,
                  worker,
                  identity,
                  pdf,
                  count,
                  search,
                  item -> {
                    if (!current.getAsBoolean()) return;
                    JSONObject opts = item.optJSONObject("options"),
                        range = item.optJSONObject("scope");
                    matchCase = opts.optBoolean("match_case");
                    wholeWords = opts.optBoolean("whole_words");
                    scope =
                        range == null
                            ? null
                            : new FindScope(range.optInt("start"), range.optInt("end"));
                    advanced.setChecked(opts.optBoolean("regex"));
                    term.setText(item.optString("query"));
                    term.setSelection(term.length());
                    labelOptions(filters);
                    submitFromKeyboard();
                  });
            } catch (JSONException e) {
              Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
            }
          });
      fields.addView(options);
      if (compact && activity.getResources().getConfiguration().screenWidthDp >= 600)
        options.addView(status);
      else fields.addView(status);
      ocrButton = new Button(activity);
      ocrButton.setAllCaps(false);
      ocrButton.setText("Recognize scanned pages…");
      ocrButton.setVisibility(View.GONE);
      if (recognition != null) {
        fields.addView(ocrButton);
        ocrButton.setOnClickListener(
            v -> {
              if (results != null && results.missing > 0)
                recognition.open(results.firstMissing, results.lastMissing, count, false);
              else if (results != null
                  && results.scanned == results.area.size()
                  && results.hits.isEmpty())
                recognition.open(
                    scope == null ? first : scope.start,
                    scope == null ? first : scope.end - 1,
                    count,
                    true);
            });
      }
      list = new ListView(activity);
      rows =
          new BaseAdapter() {
            public int getCount() {
              return results == null ? 0 : results.hits.size();
            }

            public Hit getItem(int i) {
              return results.hits.get(i);
            }

            public long getItemId(int i) {
              return i;
            }

            public View getView(int index, View recycled, ViewGroup parent) {
              LinearLayout row = (LinearLayout) recycled;
              if (row == null) {
                row = new LinearLayout(activity);
                row.setGravity(android.view.Gravity.CENTER_VERTICAL);
                View passage =
                    activity
                        .getLayoutInflater()
                        .inflate(android.R.layout.simple_list_item_2, row, false);
                passage.setFocusable(true);
                row.addView(passage, new LinearLayout.LayoutParams(0, -2, 1));
                Button copy = new Button(activity, null, android.R.attr.borderlessButtonStyle);
                copy.setAllCaps(false);
                copy.setText("Copy");
                row.addView(copy);
              }
              Hit hit = getItem(index);
              View passage = row.getChildAt(0);
              ((TextView) passage.findViewById(android.R.id.text1)).setText(hit.excerpt);
              boolean active = results != null && index == results.selected;
              passage.setSelected(active);
              ((TextView) passage.findViewById(android.R.id.text2))
                  .setText(
                      unit
                          + " "
                          + (hit.section + 1)
                          + (hit.nextEnd > 0 ? "–" + (hit.section + 2) : "")
                          + (active ? " · Current match" : ""));
              passage.setOnClickListener(v -> visit(index));
              Button copy = (Button) row.getChildAt(1);
              copy.setContentDescription("Copy result " + (index + 1));
              copy.setOnClickListener(v -> copyOptions(hit));
              return row;
            }
          };
      list.setItemsCanFocus(true);
      list.setAdapter(rows);
      fields.addView(list, new LinearLayout.LayoutParams(-1, -2, 1));
      dialog =
          new AlertDialog.Builder(activity)
              .setTitle(compact ? null : pdf ? "Find in PDF" : "Find in book")
              .setView(fields)
              .setNeutralButton("More results", null)
              .setNegativeButton("Close", null)
              .setPositiveButton("Search", null)
              .create();
    }

    void show(int direction) {
      dialog.setOnDismissListener(
          d -> {
            generation++;
            handler.removeCallbacks(delayed);
            if (showing == this) showing = null;
          });
      dialog.show();
      ReadingWindow.fitInputDialog(activity, dialog);
      dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> submitFromKeyboard());
      dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setOnClickListener(v -> more());
      list.setOnItemClickListener((parent, view, index, id) -> visit(index));
      term.addTextChangedListener(
          new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

            public void onTextChanged(CharSequence s, int start, int before, int count) {
              changed();
            }

            public void afterTextChanged(Editable s) {}
          });
      advanced.setOnCheckedChangeListener((box, checked) -> changed());
      dialog.setOnKeyListener(
          (d, key, event) -> {
            if (key == KeyEvent.KEYCODE_F3
                && (event.hasNoModifiers() || event.hasModifiers(KeyEvent.META_SHIFT_ON))) {
              if (results != null
                  && !results.hits.isEmpty()
                  && event.getAction() == KeyEvent.ACTION_DOWN
                  && event.getRepeatCount() == 0) {
                dialog.dismiss();
                step(
                    results,
                    activity,
                    worker,
                    current,
                    pdf,
                    source,
                    selection,
                    event.isShiftPressed() ? -1 : 1,
                    ++visit);
              }
              return true;
            }
            if (key != KeyEvent.KEYCODE_C
                || !event.isCtrlPressed()
                || !event.isShiftPressed()
                || results == null
                || results.hits.isEmpty()) return false;
            if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
              View focused = list.findFocus();
              int row = focused == null ? -1 : list.getPositionForView(focused);
              Hit hit =
                  row >= 0 && row < results.hits.size()
                      ? results.hits.get(row)
                      : results.location == null ? results.hits.get(0) : results.location;
              copy(hit, results, false);
            }
            return true;
          });
      term.setOnEditorActionListener(
          (v, action, event) -> {
            if (action == EditorInfo.IME_ACTION_SEARCH
                || (event != null
                    && event.getAction() == KeyEvent.ACTION_DOWN
                    && event.getKeyCode() == KeyEvent.KEYCODE_ENTER)) {
              submitFromKeyboard();
              return true;
            }
            return false;
          });
      term.requestFocus();
      if (results != null) {
        rows.notifyDataSetChanged();
        if (results.selected >= 0) list.setSelection(results.selected);
        if (direction > 0 && results.hits.size() >= results.limit) more();
        else resume();
      } else {
        changed();
        if (fromSelection) {
          fromSelection = false;
          submit();
        }
      }
    }

    private void copyOptions(Hit hit) {
      Results found = results;
      if (found == null) return;
      String context = pdf ? "Copy matching lines" : "Copy paragraph";
      new AlertDialog.Builder(activity)
          .setTitle(
              unit + " " + (hit.section + 1) + (hit.nextEnd > 0 ? "–" + (hit.section + 2) : ""))
          .setItems(
              new String[] {"Copy match", context},
              (d, which) -> {
                copy(hit, found, which == 1);
              })
          .setNegativeButton("Cancel", null)
          .show();
    }

    private void copy(Hit hit, Results found, boolean surrounding) {
      boolean cite = ReadingWindow.copyWithSource(activity);
      int request = ++copyRequest;
      worker.execute(
          () -> {
            try {
              String quote =
                  Native.copySearchResult(
                      source.handle(),
                      pdf,
                      hit.section,
                      hit.start,
                      hit.end,
                      hit.nextEnd,
                      found.query,
                      found.flags,
                      surrounding,
                      filename,
                      cite);
              activity.runOnUiThread(
                  () -> {
                    if (request != copyRequest
                        || !current.getAsBoolean()
                        || activity.isDestroyed()
                        || activity.isFinishing()) return;
                    ReadingWindow.copyText(activity, quote);
                  });
            } catch (IOException e) {
              activity.runOnUiThread(
                  () -> {
                    if (current.getAsBoolean())
                      Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                  });
            }
          });
    }

    private void labelOptions(Button button) {
      int count = (matchCase ? 1 : 0) + (wholeWords ? 1 : 0) + (scope == null ? 0 : 1);
      button.setText(count == 0 ? "Options" : "Options (" + count + ")");
      button.setContentDescription(
          "Search options"
              + (matchCase ? ", match case" : "")
              + (wholeWords ? ", whole words" : "")
              + (scope == null ? "" : ", " + scope.label(unit)));
    }

    private void showOptions(Button button) {
      FindScope.options(
          activity,
          unit,
          first,
          count,
          matchCase,
          wholeWords,
          scope,
          (newCase, newWords, newScope) -> {
            if (matchCase == newCase
                && wholeWords == newWords
                && java.util.Objects.equals(scope, newScope)) return;
            boolean repeat = results != null;
            matchCase = newCase;
            wholeWords = newWords;
            scope = newScope;
            labelOptions(button);
            changed();
            if (repeat) submit();
          });
    }

    private void submitFromKeyboard() {
      android.view.inputmethod.InputMethodManager keyboard =
          activity.getSystemService(android.view.inputmethod.InputMethodManager.class);
      if (keyboard != null) keyboard.hideSoftInputFromWindow(term.getWindowToken(), 0);
      submit();
    }

    void visit(int index) {
      if (!current.getAsBoolean() || results == null || index >= results.hits.size()) return;
      results.selected = index;
      Hit hit = results.hits.get(index);
      results.location = hit;
      dialog.dismiss();
      selection.open(hit.section, hit.start, hit.end, hit.nextEnd);
    }

    void changed() {
      generation++;
      scanning = false;
      handler.removeCallbacks(delayed);
      draft = term.getText().toString();
      clear.setEnabled(!draft.isEmpty());
      regex = advanced.isChecked();
      results = null;
      rows.notifyDataSetChanged();
      term.setError(null);
      ocrButton.setVisibility(View.GONE);
      dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setVisibility(View.GONE);
      String q = regex ? draft : draft.trim();
      dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(!q.isEmpty());
      if (q.isEmpty()) status.setText("");
      else if (regex || q.codePointCount(0, q.length()) < 2)
        status.setText("Press Search to find matches");
      else {
        status.setText("");
        handler.postDelayed(delayed, 300);
      }
    }

    void submit() {
      handler.removeCallbacks(delayed);
      if (!current.getAsBoolean()) return;
      String q = regex ? draft : draft.trim();
      if (q.isEmpty()) return;
      if (results == null || !results.query.equals(q) || results.flags != flags()) {
        int token = ++generation;
        int searchFlags = flags();
        scanning = false;
        status.setText("Preparing search…");
        worker.execute(
            () -> {
              if (generation != token || !current.getAsBoolean()) return;
              String invalid = null;
              try {
                Native.checkSearch(q, searchFlags);
              } catch (IOException e) {
                invalid = e.getMessage() == null ? "Invalid search" : e.getMessage().trim();
              }
              String error = invalid;
              activity.runOnUiThread(
                  () -> {
                    if (generation != token || !current.getAsBoolean()) return;
                    if (error != null) {
                      status.setText(error.substring(error.lastIndexOf('\n') + 1));
                      term.setError(error);
                      term.requestFocus();
                      return;
                    }
                    results =
                        new Results(
                            q, searchFlags, first, scope == null ? new FindScope(0, count) : scope);
                    rows.notifyDataSetChanged();
                    resume();
                  });
            });
        return;
      }
      resume();
    }

    void more() {
      if (results == null) return;
      results.limit = results.hits.size() + BATCH_SIZE;
      resume();
    }

    void resume() {
      if (scanning || results == null || !current.getAsBoolean()) return;
      Results r = results;
      boolean noMatches = r.scanned == r.area.size() && r.hits.isEmpty();
      ocrButton.setText(
          r.missing > 0 ? "Recognize scanned pages…" : "Recognize text in page images…");
      ocrButton.setVisibility(
          (r.missing > 0 || noMatches) && recognition != null ? View.VISIBLE : View.GONE);
      boolean pending = r.scanned < r.area.size() && r.hits.size() < r.limit;
      boolean paused = r.scanned < r.area.size() && !pending;
      dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setVisibility(paused ? View.VISIBLE : View.GONE);
      long now = SystemClock.uptimeMillis();
      if (!pending || r.scanned == 0 || now - lastStatus > 350) {
        String matches = r.hits.size() + (r.hits.size() == 1 ? " match" : " matches");
        if (pending)
          status.setText(
              "Searching… "
                  + r.scanned
                  + " / "
                  + r.area.size()
                  + (r.hits.isEmpty() ? "" : " · " + matches));
        else
          status.setText(
              (r.hits.isEmpty() ? "No matches" : matches)
                  + (paused ? " so far" : "")
                  + (scope == null ? "" : " · " + scope.label(unit))
                  + (r.missing == 0
                      ? ""
                      : " · "
                          + r.missing
                          + (r.missing == 1 ? " page" : " pages")
                          + " without searchable text")
                  + (r.skipped == 0 ? "" : " · " + r.skipped + " unreadable"));
        lastStatus = now;
      }
      if (!pending) return;
      scanning = true;
      int token = generation, scanned = r.scanned, from = r.fromByte, units = r.utf16;
      int remaining = r.limit - r.hits.size();
      worker.execute(() -> slice(r, token, scanned, from, units, remaining));
    }

    void slice(Results r, int token, int scanned, int from, int units, int remaining) {
      ArrayList<Hit> batch = new ArrayList<>();
      int missing = 0, firstBlank = Integer.MAX_VALUE, lastBlank = 0;
      int skipped = 0, stop = Math.min(r.area.size(), scanned + 8);
      long deadline = SystemClock.uptimeMillis() + 65;
      do {
        if (generation != token || !current.getAsBoolean()) return;
        int section = r.area.step(r.origin, scanned);
        try {
          JSONArray data =
              new JSONArray(
                  Native.searchBatch(
                      source.handle(),
                      pdf,
                      section,
                      r.query,
                      r.flags,
                      from,
                      units,
                      remaining - batch.size(),
                      section + 1 < r.area.end));
          if (data.optBoolean(3, false)) {
            missing++;
            firstBlank = Math.min(firstBlank, section);
            lastBlank = Math.max(lastBlank, section);
          }
          from = data.getInt(0);
          units = data.getInt(1);
          JSONArray hits = data.getJSONArray(2);
          for (int i = 0; i < hits.length(); i++) batch.add(new Hit(section, hits.getJSONArray(i)));
        } catch (IOException | JSONException e) {
          skipped++;
          from = -1;
        }
        if (from < 0) {
          scanned++;
          from = 0;
          units = 0;
        }
      } while (scanned < stop && batch.size() < remaining && SystemClock.uptimeMillis() < deadline);
      final int newMissing = missing, minBlank = firstBlank, maxBlank = lastBlank;
      final int next = scanned, byteOffset = from, utf16 = units, unreadable = skipped;
      activity.runOnUiThread(
          () -> {
            if (generation != token || results != r || !current.getAsBoolean()) return;
            scanning = false;
            r.scanned = next;
            r.fromByte = byteOffset;
            r.utf16 = utf16;
            r.skipped += unreadable;
            r.missing += newMissing;
            r.firstMissing = Math.min(r.firstMissing, minBlank);
            r.lastMissing = Math.max(r.lastMissing, maxBlank);
            if (!batch.isEmpty()) {
              if (r.location != null && r.selected < 0) {
                int i = indexOf(batch, r.location);
                if (i >= 0) r.selected = r.hits.size() + i;
              }
              r.hits.addAll(batch);
              rows.notifyDataSetChanged();
            }
            resume();
          });
    }
  }
}
