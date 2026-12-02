package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.ArrayList;
import java.util.concurrent.*;
import java.util.regex.*;
import org.json.*;

public final class ReaderActivity extends Activity
    implements ReadingPage.Listener, ReadingWindow.Listener {
  private ReadingWindow window;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private ReadingPage page;
  private TextView status;
  private SharedPreferences prefs;
  private Uri uri;
  private String identity;
  private long book;
  private JSONArray chapters, fields, contents;
  private int chapter, font;
  private volatile int generation, figureRequest;
  private boolean loading;
  private final ArrayList<Button> controls = new ArrayList<>();

  @Override
  public void onCreate(Bundle saved) {
    super.onCreate(saved);
    DocumentAccess.cleanStaleCopies(this);
    prefs = getSharedPreferences("reader", MODE_PRIVATE);
    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setOnApplyWindowInsetsListener(
        (v, insets) -> {
          v.setPadding(
              insets.getSystemWindowInsetLeft(),
              insets.getSystemWindowInsetTop(),
              insets.getSystemWindowInsetRight(),
              insets.getSystemWindowInsetBottom());
          return insets;
        });
    LinearLayout bar = new LinearLayout(this);
    button(bar, "Open", v -> pick());
    controls.add(button(bar, "Contents", v -> contents()));
    controls.add(button(bar, "Aa", v -> typeSize()));
    controls.add(button(bar, "More", v -> more()));
    root.addView(bar);
    page = new ReadingPage(this, this);
    root.addView(page, new LinearLayout.LayoutParams(-1, 0, 1));
    LinearLayout footer = new LinearLayout(this);
    controls.add(button(footer, "‹", v -> turn(false)));
    status = new TextView(this);
    status.setGravity(Gravity.CENTER);
    footer.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
    controls.add(button(footer, "›", v -> turn(true)));
    root.addView(footer);
    setContentView(root);
    window = new ReadingWindow(this, bar, footer, this);
    contrast(window.highContrast());
    setReady(false);
    status.setText("Open an EPUB, PDF or comic");
    Uri initial = getIntent().getData();
    if (initial == null && saved != null) initial = saved.getParcelable("uri");
    if (initial == null && prefs.contains("last")) initial = Uri.parse(prefs.getString("last", ""));
    if (initial != null) {
      Uri readable = DocumentAccess.readableHandle(this, initial);
      if (readable != null) open(readable);
      else {
        status.setText("Select the book again to restore your place");
        new AlertDialog.Builder(this)
            .setTitle("File access expired")
            .setMessage("Select the book again to return to your saved place.")
            .setPositiveButton("Open", (dialog, which) -> pick())
            .setNegativeButton("Cancel", null)
            .show();
      }
    }
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    setIntent(intent);
    if (intent.getData() != null) open(intent.getData());
  }

  private Button button(LinearLayout row, String label, View.OnClickListener action) {
    Button b = new Button(this);
    b.setText(label);
    b.setAllCaps(false);
    b.setMinWidth(0);
    b.setMinimumWidth(0);
    b.setOnClickListener(action);
    row.addView(b);
    return b;
  }

  private void setReady(boolean ready) {
    for (Button b : controls) b.setEnabled(ready);
  }

  private void pick() {
    startActivityForResult(
        new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
            .addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION
                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),
        1);
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null)
      open(data.getData());
  }

  private String key(String field) {
    return identity + "#" + field;
  }

  private void save() {
    if (book != 0 && !loading && uri != null) {
      prefs
          .edit()
          .putString(key("spine"), chapters.optJSONArray(chapter).optString(0))
          .putInt(key("offset"), page.anchor())
          .putInt(key("figure"), page.figure())
          .putInt(key("font"), font)
          .apply();
    }
  }

  @Override
  protected void onPause() {
    save();
    super.onPause();
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    state.putParcelable("uri", uri);
  }

  private static void release(long handle) {
    if (handle != 0) Native.close(handle);
  }

  private void open(Uri selected) {
    save();
    int token = ++generation;
    loading = true;
    setReady(false);
    status.setText("Opening…");
    try {
      getContentResolver()
          .takePersistableUriPermission(selected, Intent.FLAG_GRANT_READ_URI_PERMISSION);
    } catch (SecurityException ignored) {
    }
    worker.execute(
        () -> {
          long handle = 0;
          try {
            if (!"epub".equals(DocumentAccess.kind(this, selected))) {
              runOnUiThread(
                  () -> {
                    if (token != generation) return;
                    loading = false;
                    setReady(book != 0);
                    status.setText(book == 0 ? "Open a book" : "Return to your EPUB");
                    prefs.edit().putString("last", selected.toString()).apply();
                    startActivity(
                        new Intent(this, FixedActivity.class)
                            .setData(selected)
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
                  });
              return;
            }
            final String key;
            try (ParcelFileDescriptor fd = DocumentAccess.open(this, selected, false)) {
              key = DocumentAccess.positionKey(this, selected, fd);
              handle = Native.open(fd.getFd());
            }
            JSONObject outline = new JSONObject(Native.outline(handle));
            final long opened = handle;
            runOnUiThread(
                () -> {
                  if (token != generation) {
                    release(opened);
                    return;
                  }
                  release(book);
                  book = opened;
                  uri = selected;
                  identity = key;
                  prefs.edit().putString("last", selected.toString()).apply();
                  chapters = outline.optJSONArray("chapters");
                  contents = outline.optJSONArray("contents");
                  fields = outline.optJSONArray("fields");
                  String spine = prefs.getString(key("spine"), "");
                  int target = 0;
                  for (int i = 0; i < chapters.length(); i++)
                    if (chapters.optJSONArray(i).optString(0).equals(spine)) {
                      target = i;
                      break;
                    }
                  font = prefs.getInt(key("font"), 21);
                  page.font(font);
                  load(
                      target,
                      prefs.getInt(key("offset"), 0),
                      prefs.getInt(key("figure"), -1),
                      prefs.contains(key("offset")) ? 0 : 1);
                });
          } catch (Exception e) {
            release(handle);
            runOnUiThread(
                () -> {
                  if (token == generation) failure(e);
                });
          }
        });
  }

  private void failure(Exception e) {
    loading = false;
    setReady(book != 0);
    status.setText(book == 0 ? "Select the book using Open" : "Could not open document");
    new AlertDialog.Builder(this)
        .setTitle("Reading error")
        .setMessage(e.getMessage())
        .setPositiveButton("OK", null)
        .show();
  }

  private void load(int target, int anchor) {
    load(target, anchor, -1, anchor == 0 ? 1 : anchor == Integer.MAX_VALUE ? -1 : 0);
  }

  private void load(int target, int anchor, int figure, int direction) {
    load(target, anchor, figure, direction, "");
  }

  private void load(int target, int anchor, int figure, int direction, String fragment) {
    if (target < 0 || target >= chapters.length()) return;
    int token = ++generation;
    final long handle = book;
    loading = true;
    setReady(false);
    status.setText("Opening chapter…");
    worker.execute(
        () -> {
          String text;
          int targetOffset = anchor;
          int[] positions = {};
          String[] captions = {};
          boolean only = false;
          try {
            text = Native.readChapter(handle, target, fragment);
            JSONObject metadata = new JSONObject(Native.figures(handle));
            if (!fragment.isEmpty()) targetOffset = metadata.optInt("anchor", 0);
            JSONArray entries = metadata.getJSONArray("figures");
            positions = new int[entries.length()];
            captions = new String[entries.length()];
            for (int i = 0; i < entries.length(); i++) {
              JSONArray entry = entries.getJSONArray(i);
              positions[i] = entry.getInt(0);
              captions[i] = entry.getString(1);
            }
            only = metadata.getBoolean("imageOnly");
          } catch (IOException | JSONException e) {
            text = "Could not display this chapter: " + e.getMessage();
            positions = new int[0];
            captions = new String[0];
            only = false;
          }
          final String result = text;
          final int destination = targetOffset;
          final int[] offsets = positions;
          final String[] labels = captions;
          final boolean imageOnly = only;
          runOnUiThread(
              () -> {
                if (token == generation) {
                  chapter = target;
                  loading = false;
                  setReady(true);
                  page.show(result, destination, figure, direction, offsets, labels, imageOnly);
                  save();
                }
              });
        });
  }

  @Override
  public void illustrationChanged(int index) {
    int token = ++figureRequest;
    if (index < 0 || book == 0) return;
    final int location = chapter;
    final long handle = book;
    worker.execute(
        () -> {
          if (token != figureRequest) return;
          try {
            byte[] bytes = Native.figure(handle, location, index);
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
            if (options.outWidth <= 0 || options.outHeight <= 0)
              throw new IOException("Unsupported illustration");
            options.inJustDecodeBounds = false;
            options.inSampleSize = 1;
            while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize > 2560)
              options.inSampleSize *= 2;
            Bitmap image = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
            if (image == null) throw new IOException("Could not decode illustration");
            runOnUiThread(
                () -> {
                  if (token == figureRequest) page.imageResult(image, null);
                });
          } catch (IOException e) {
            runOnUiThread(
                () -> {
                  if (token == figureRequest) page.imageResult(null, e.getMessage());
                });
          }
        });
  }

  @Override
  public void turn(boolean forward) {
    if (loading || book == 0) return;
    if (page.step(forward)) {
      save();
      return;
    }
    load(chapter + (forward ? 1 : -1), forward ? 0 : Integer.MAX_VALUE);
  }

  @Override
  public void pageChanged(int number, int total) {
    if (status != null && chapters != null)
      status.setText(
          "Chapter " + (chapter + 1) + " of " + chapters.length() + " · " + number + "/" + total);
  }

  private void contents() {
    String[] names = new String[contents.length()];
    for (int i = 0; i < names.length; i++) {
      JSONArray entry = contents.optJSONArray(i);
      StringBuilder label = new StringBuilder();
      for (int d = 0; d < Math.min(6, entry.optInt(3)); d++) label.append("    ");
      names[i] = label.append(entry.optString(2)).toString();
    }
    new AlertDialog.Builder(this)
        .setTitle("Contents")
        .setItems(
            names,
            (dialog, i) -> {
              JSONArray entry = contents.optJSONArray(i);
              String fragment = entry.optString(1);
              load(entry.optInt(0), 0, -1, fragment.isEmpty() ? 1 : 0, fragment);
            })
        .show();
  }

  private void typeSize() {
    String[] sizes = {"16", "18", "21", "24", "28", "32", "38"};
    new AlertDialog.Builder(this)
        .setTitle("Text size")
        .setItems(
            sizes,
            (d, i) -> {
              font = Integer.parseInt(sizes[i]);
              page.font(font);
              save();
            })
        .show();
  }

  @Override
  public void contrast(boolean high) {
    page.contrast(high);
  }

  @Override
  public void toggleControls() {
    if (book != 0 && !loading) window.toggle();
  }

  @Override
  public boolean dispatchKeyEvent(KeyEvent event) {
    if (window != null && book != 0 && window.key(event)) return true;
    return super.dispatchKeyEvent(event);
  }

  @Override
  public void onBackPressed() {
    if (window != null && window.hidden()) window.toggle();
    else super.onBackPressed();
  }

  private void more() {
    new AlertDialog.Builder(this)
        .setItems(
            new String[] {"Book details", "Find in book", "Hide controls", "Reading options"},
            (d, i) -> {
              if (i == 2) {
                toggleControls();
                return;
              }
              if (i == 3) {
                window.options();
                return;
              }
              if (i == 0) {
                StringBuilder text = new StringBuilder();
                for (int j = 0; j < fields.length(); j++) {
                  JSONArray f = fields.optJSONArray(j);
                  text.append(f.optString(0)).append("\n").append(f.optString(1)).append("\n\n");
                }
                new AlertDialog.Builder(this)
                    .setTitle("Book details")
                    .setMessage(text)
                    .setPositiveButton("Close", null)
                    .show();
              } else {
                EditText term = new EditText(this);
                term.setSingleLine(true);
                new AlertDialog.Builder(this)
                    .setTitle("Find in book")
                    .setView(term)
                    .setPositiveButton(
                        "Search", (dialog, which) -> search(term.getText().toString().trim()))
                    .setNegativeButton("Cancel", null)
                    .show();
              }
            })
        .show();
  }

  private void search(String term) {
    if (term.isEmpty()) return;
    final long handle = book;
    final int token = generation, count = chapters.length();
    Pattern pattern =
        Pattern.compile(Pattern.quote(term), Pattern.CASE_INSENSITIVE | Pattern.UNICODE_CASE);
    status.setText("Searching…");
    worker.execute(
        () -> {
          ArrayList<String> labels = new ArrayList<>();
          ArrayList<int[]> targets = new ArrayList<>();
          for (int c = 0; c < count && labels.size() < 100; c++) {
            if (token != generation) return;
            try {
              String text = Native.chapter(handle, c);
              Matcher m = pattern.matcher(text);
              while (m.find() && labels.size() < 100) {
                labels.add(
                    "Chapter "
                        + (c + 1)
                        + " · "
                        + text.substring(m.start(), Math.min(text.length(), m.end() + 45)));
                targets.add(new int[] {c, m.start()});
              }
            } catch (IOException ignored) {
            }
          }
          runOnUiThread(
              () -> {
                if (token != generation) return;
                page.refreshStatus();
                new AlertDialog.Builder(this)
                    .setTitle(labels.isEmpty() ? "No matches" : "Matches (up to 100)")
                    .setItems(
                        labels.toArray(new String[0]),
                        (d, i) -> load(targets.get(i)[0], targets.get(i)[1], -1, 0))
                    .setNegativeButton("Close", null)
                    .show();
              });
        });
  }

  @Override
  protected void onDestroy() {
    ++generation;
    ++figureRequest;
    final long old = book;
    worker.execute(() -> release(old));
    worker.shutdown();
    super.onDestroy();
  }
}
