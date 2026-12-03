package org.rustreader.app;

import android.app.*;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.widget.*;
import java.util.concurrent.*;

public final class FixedActivity extends Activity
    implements SpreadView.Listener, ReadingWindow.Listener {
  private ReadingWindow window;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private FixedDocument document;
  private PdfTools tools;
  private SpreadView view;
  private TextView status;
  private Button toggle;
  private FixedPosition position;
  private volatile int ticket;
  private boolean ready;
  private java.util.function.Consumer<org.json.JSONArray> updateFields;
  private boolean inspectingComic;
  private volatile android.util.Size viewport;
  private FixedDocument.PageImage[] openingImages;
  private android.util.Size openingSize;

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    Uri uri = getIntent().getData();
    if (uri == null) {
      finish();
      return;
    }
    boolean fileManager = Intent.ACTION_VIEW.equals(getIntent().getAction());
    android.util.DisplayMetrics metrics = getResources().getDisplayMetrics();
    viewport = new android.util.Size(metrics.widthPixels, metrics.heightPixels);
    // Opening the descriptor and drawing the saved spread can overlap
    // Android's creation of the window and its first surface.
    worker.execute(() -> open(uri, fileManager));
    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setOnApplyWindowInsetsListener(
        (v, i) -> {
          v.setPadding(
              i.getSystemWindowInsetLeft(),
              i.getSystemWindowInsetTop(),
              i.getSystemWindowInsetRight(),
              i.getSystemWindowInsetBottom());
          return i;
        });
    LinearLayout top = new LinearLayout(this);
    root.addView(top);
    if (fileManager) button(top, "Open", this::pick);
    else button(top, "Books", this::finish);
    toggle =
        button(
            top,
            "Spread",
            () -> {
              if (document != null) {
                position.spread = !position.spread;
                position.resetPan();
                render();
              }
            });
    button(top, "Fit width", () -> view.fit(false));

    button(
        top,
        "Details",
        () -> {
          if (tools != null) tools.inspect(false, document.name);
          else if (document != null) inspectComic();
        });
    button(
        top,
        "More",
        () -> {
          if (document == null) return;
          String[] choices =
              tools == null
                  ? new String[] {"Fit page", "Hide controls", "Reading options"}
                  : new String[] {
                    "Fit page", "Hide controls", "Reading options", "Contents", "Find in PDF"
                  };
          new AlertDialog.Builder(this)
              .setItems(
                  choices,
                  (dialog, i) -> {
                    switch (i) {
                      case 0:
                        view.fit(true);
                        break;
                      case 1:
                        window.toggle();
                        break;
                      case 2:
                        window.options();
                        break;
                      case 3:
                        tools.inspect(true, document.name);
                        break;
                      case 4:
                        tools.find(position.count);
                        break;
                    }
                  })
              .show();
        });
    view = new SpreadView(this, this);
    root.addView(view, new LinearLayout.LayoutParams(-1, 0, 1));
    LinearLayout bottom = new LinearLayout(this);
    root.addView(bottom);
    button(bottom, "‹", () -> turn(false));
    status = new TextView(this);
    status.setGravity(Gravity.CENTER);
    bottom.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
    status.setOnClickListener(v -> jump());
    button(bottom, "Go to", this::jump);
    button(bottom, "›", () -> turn(true));
    setContentView(root);
    window = new ReadingWindow(this, top, bottom, this);
    contrast(window.highContrast());
    if (state != null && state.getBoolean("focus")) window.toggle();
    status.setText("Opening…");
  }

  private void open(Uri uri, boolean fileManager) {
    FixedDocument opened = null;
    try {
      DocumentAccess.cleanStaleCopies(this);
      if (fileManager) DocumentAccess.retain(this, uri);
      opened = new FixedDocument(this, uri);
      FixedPosition restored =
          new FixedPosition(Positions.book(this, opened.identity), opened.count);
      android.util.Size size = viewport;
      FixedDocument.PageImage[] images =
          opened.render(
              restored.start(),
              restored.end(),
              Math.max(1, size.getWidth()),
              Math.max(1, size.getHeight()),
              restored.zoom,
              restored.fitPage);
      final FixedDocument book = opened;
      runOnUiThread(
          () -> {
            if (isDestroyed() || isFinishing()) {
              book.close();
              return;
            }
            // Only a successfully decoded document may replace the launcher’s
            // last book. An expired grant or corrupt download is recoverable.
            Positions.app(this).edit().putString("last", uri.toString()).apply();
            document = book;
            position = restored;
            android.os.ParcelFileDescriptor textFd = book.takeTextDescriptor();
            if (textFd != null) tools = new PdfTools(this, textFd);
            openingImages = images;
            openingSize = size;
            showOpening();
          });
    } catch (Exception e) {
      if (opened != null) opened.close();
      runOnUiThread(() -> error(e));
    }
  }

  private void showOpening() {
    if (openingImages == null || view.getWidth() <= 0 || view.getHeight() <= 0) return;
    FixedDocument.PageImage[] images = openingImages;
    openingImages = null;
    showPages(position.start(), position.end(), images);
    // Only refine if the actual viewport differs from our startup estimate.
    if (openingSize.getWidth() != view.getWidth()
        || (position.fitPage && openingSize.getHeight() != view.getHeight())) renderViewport();
  }

  private void inspectComic() {
    FixedDocument book = document;
    if (!book.deferredFields) {
      BookDetails.show(this, book.name, book.fields);
      return;
    }
    updateFields = BookDetails.show(this, book.name, book.fields, "Reading ComicInfo.xml…");
    if (inspectingComic) return;
    inspectingComic = true;
    new Thread(
            () -> {
              try {
                org.json.JSONArray fields = book.readComicDetails();
                runOnUiThread(
                    () -> {
                      if (isDestroyed() || isFinishing()) return;
                      inspectingComic = false;
                      book.deferredFields = false;
                      book.fields = fields;
                      updateFields.accept(fields);
                      updateFields = null;
                    });
              } catch (Exception e) {
                runOnUiThread(
                    () -> {
                      inspectingComic = false;
                      if (!isDestroyed() && !isFinishing()) error(e);
                    });
              }
            },
            "comic details")
        .start();
  }

  private void pick() {
    startActivityForResult(DocumentAccess.picker(), 1);
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null) {
      Uri selected = data.getData();
      DocumentAccess.retain(this, selected);
      startActivity(
          new Intent(this, ReaderActivity.class)
              .setData(selected)
              .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
    }
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    state.putBoolean("focus", window.hidden());
  }

  private Button button(LinearLayout row, String text, Runnable run) {
    Button b = new Button(this);
    b.setText(text);
    b.setAllCaps(false);
    b.setMinWidth(0);
    b.setMinimumWidth(0);
    row.addView(b);
    b.setOnClickListener(v -> run.run());
    return b;
  }

  private void render() {
    ready = false;
    renderViewport();
  }

  @Override
  public void viewportChanged() {
    if (view.getWidth() <= 0 || view.getHeight() <= 0) return;
    viewport = new android.util.Size(view.getWidth(), view.getHeight());
    if (openingImages != null) showOpening();
    else renderViewport();
  }

  private void renderViewport() {
    if (document == null || view.getWidth() == 0 || view.getHeight() == 0) return;
    int width = view.getWidth(), height = view.getHeight();
    float level = position.zoom;
    boolean fit = position.fitPage;
    int id = ++ticket, first = position.start(), last = position.end();
    FixedDocument doc = document;
    toggle.setText(position.spread ? "Single page" : "Two pages");
    if (!ready)
      status.postDelayed(
          () -> {
            if (id == ticket && !ready && !isDestroyed())
              status.setText("Loading " + (first + 1) + "…");
          },
          250);
    worker.execute(
        () -> {
          try {
            if (id != ticket) return;
            FixedDocument.PageImage[] images = doc.render(first, last, width, height, level, fit);
            runOnUiThread(
                () -> {
                  if (id != ticket || isDestroyed()) return;
                  showPages(first, last, images);
                });
          } catch (Exception e) {
            runOnUiThread(
                () -> {
                  if (id == ticket) error(e);
                });
          }
        });
  }

  private void showPages(int first, int last, FixedDocument.PageImage[] images) {
    toggle.setText(position.spread ? "Single page" : "Two pages");
    if (ready) view.show(first, images, view.zoom(), view.x(), view.y(), view.fitsPage());
    else view.show(first, images, position.zoom, position.x, position.y, position.fitPage);
    ready = true;
    status.setText((first + 1) + (last > first + 1 ? "–" + last : "") + " of " + position.count);
    String description = "Page " + status.getText();
    for (int i = 0; i < images.length; i++) {
      if (images[i].bitmap == null)
        description += " · Page " + (first + i + 1) + " could not be read";
    }
    view.setContentDescription(description);
    moved();
  }

  @Override
  public void contrast(boolean high) {
    view.setBackgroundColor(high ? 0xffffffff : 0xffdeded8);
  }

  @Override
  public void toggleControls() {
    if (document != null) window.toggle();
  }

  @Override
  public boolean dispatchKeyEvent(android.view.KeyEvent event) {
    if (window != null && document != null && window.key(event)) return true;
    return super.dispatchKeyEvent(event);
  }

  @Override
  public void onBackPressed() {
    if (window != null && window.hidden()) window.toggle();
    else super.onBackPressed();
  }

  @Override
  public void turn(boolean forward) {
    if (document == null) return;
    if (forward) {
      if (position.end() >= position.count) return;
      position.page = position.end();
    } else {
      if (position.start() == 0) return;
      position.page = position.start() - 1;
      position.page = position.start();
    }
    position.resetPan();
    render();
  }

  void goToPage(int number) {
    if (number < 1 || number > position.count) throw new IllegalArgumentException("Invalid page");
    position.page = number - 1;
    position.resetPan();
    render();
  }

  void highlight(int target, float[] bounds) {
    if (target >= position.start() && target < position.end()) view.highlight(target, bounds);
  }

  private void jump() {
    if (document == null) return;
    EditText input = new EditText(this);
    input.setInputType(InputType.TYPE_CLASS_NUMBER);
    input.setText(Integer.toString(position.page + 1));
    input.selectAll();
    new AlertDialog.Builder(this)
        .setTitle("Page (1–" + position.count + ")")
        .setView(input)
        .setPositiveButton(
            "Go",
            (d, w) -> {
              try {
                int n = Integer.parseInt(input.getText().toString());
                goToPage(n);
              } catch (IllegalArgumentException e) {
                Toast.makeText(this, "Enter a page from 1 to " + position.count, Toast.LENGTH_SHORT)
                    .show();
              }
            })
        .setNegativeButton("Cancel", null)
        .show();
  }

  @Override
  public void moved() {
    if (!ready) return;
    position.save(view);
  }

  private void error(Exception e) {
    if (isDestroyed()) return;
    status.setText("Page unavailable");
    new AlertDialog.Builder(this)
        .setTitle("Reading error")
        .setMessage(e.getMessage())
        .setPositiveButton("Close", null)
        .show();
  }

  @Override
  protected void onPause() {
    moved();
    super.onPause();
  }

  @Override
  protected void onDestroy() {
    ++ticket;
    if (tools != null) tools.close();
    FixedDocument old = document;
    if (old != null) worker.execute(old::close);
    worker.shutdown();
    super.onDestroy();
  }
}
