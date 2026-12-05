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
  private Bookmarks marks;
  private FileExport export;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private FixedDocument document;
  private PdfTools tools;
  private SpreadView view;
  private TextView status;
  private Button find, toggle, returnButton, previous, next;
  private FixedPosition position;
  private volatile int ticket;
  private boolean ready;
  private int focusPage = -1;
  private float[] focusBounds, linkPoint;
  private final java.util.ArrayDeque<Bundle> history = new java.util.ArrayDeque<>();
  private java.util.function.Consumer<org.json.JSONArray> updateFields;
  private boolean inspectingComic;
  private volatile android.util.Size viewport;
  private FixedDocument.PageImage[] openingImages;
  private android.util.Size openingSize;

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    export = new FileExport(this, state);
    Uri uri = getIntent().getData();
    if (uri == null) {
      finish();
      return;
    }
    if (state != null) {
      java.util.ArrayList<Bundle> saved = state.getParcelableArrayList("history");
      if (saved != null) history.addAll(saved);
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
    android.widget.HorizontalScrollView toolbar = new android.widget.HorizontalScrollView(this);
    toolbar.setHorizontalScrollBarEnabled(false);
    toolbar.addView(top);
    root.addView(toolbar);
    if (fileManager) button(top, "Open", this::pick);
    else button(top, "Books", this::finish);
    toggle =
        button(
            top,
            "Spread",
            () -> {
              if (document != null) {
                position.autoSpread = false;
                position.spread = !position.spread;
                position.resetPan();
                render();
              }
            });
    button(top, "Fit width", () -> view.fit(false));
    find = button(top, "Find", this::findText);
    find.setVisibility(android.view.View.GONE);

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
          java.util.ArrayList<String> choices =
              new java.util.ArrayList<>(
                  java.util.Arrays.asList(
                      "Fit page",
                      "Hide controls",
                      "Reading options",
                      "Bookmarks",
                      "Notes & highlights"));
          choices.add("Page layout");
          choices.add("Keyboard controls");
          if (tools != null) choices.add("Page actions");
          choices.add("Page thumbnails");
          if (tools != null) {
            choices.add("Contents");
            choices.add("Find in PDF");
            choices.add("Extract content");
            choices.add("Select PDF text");
            choices.add("Select PDF region");
          }
          if (!history.isEmpty()) choices.add("Back to reading position");
          new AlertDialog.Builder(this)
              .setItems(
                  choices.toArray(new String[0]),
                  (dialog, i) -> {
                    switch (choices.get(i)) {
                      case "Page actions":
                        pageActions();
                        break;
                      case "Keyboard controls":
                        window.help();
                        break;
                      case "Fit page":
                        view.fit(true);
                        break;
                      case "Hide controls":
                        window.toggle();
                        break;
                      case "Reading options":
                        window.options();
                        break;
                      case "Page layout":
                        layoutOptions();
                        break;
                      case "Page thumbnails":
                        new PageThumbnails(this, document, worker, this::goToPage)
                            .show(position.page);
                        break;
                      case "Bookmarks":
                        bookmarks(false);
                        break;
                      case "Notes & highlights":
                        bookmarks(true);
                        break;
                      case "Back to reading position":
                        back();
                        break;
                      case "Select PDF region":
                        drawRegion();
                        break;
                      case "Select PDF text":
                        view.selectText(true);
                        Toast.makeText(
                                this,
                                "Drag from the first to the last word on the spread",
                                Toast.LENGTH_LONG)
                            .show();
                        break;
                      case "Contents":
                        tools.inspect(true, document.name);
                        break;
                      case "Extract content":
                        int first = position.start(), end = position.end();
                        if (end == first + 1)
                          tools.extract(first, position.count, document.name, export);
                        else
                          new AlertDialog.Builder(this)
                              .setTitle("Extract from page")
                              .setItems(
                                  new String[] {"Page " + (first + 1), "Page " + (first + 2)},
                                  (dialog2, index) ->
                                      tools.extract(
                                          first + index, position.count, document.name, export))
                              .show();
                        break;
                      case "Find in PDF":
                        findText();
                        break;
                    }
                  })
              .show();
        });
    view = new SpreadView(this, this);
    root.addView(view, new LinearLayout.LayoutParams(-1, 0, 1));
    LinearLayout bottom = new LinearLayout(this);
    root.addView(bottom);
    returnButton = button(bottom, "Back", this::back);
    returnButton.setContentDescription("Back to reading position");
    returnButton.setVisibility(android.view.View.GONE);
    previous = button(bottom, "‹", () -> turn(false));
    previous.setContentDescription("Previous page");
    status = new TextView(this);
    status.setGravity(Gravity.CENTER);
    bottom.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
    status.setOnClickListener(v -> jump());
    button(bottom, "Go to", this::jump);
    next = button(bottom, "›", () -> turn(true));
    next.setContentDescription("Next page");
    setContentView(root);
    window = new ReadingWindow(this, top, bottom, view, this);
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
      restored.orient(size.getWidth(), size.getHeight());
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
            marks =
                new Bookmarks(this, book.identity, worker, () -> view.highlights(marks.entries()));
            marks.refresh();
            window.style.open(Positions.book(this, book.identity));
            android.os.ParcelFileDescriptor textFd = book.takeTextDescriptor();
            if (textFd != null) {
              tools = new PdfTools(this, textFd);
              find.setVisibility(android.view.View.VISIBLE);
            }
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
    if (position.orient(view.getWidth(), view.getHeight())) {
      render();
      return;
    }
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
    if (request == FileExport.REQUEST) {
      export.finish(
          result == RESULT_OK && data != null ? data.getData() : null, getIntent().getData());
      return;
    }
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null) {
      Uri selected = data.getData();
      DocumentAccess.retain(this, selected);
      startActivity(
          new Intent(this, ReaderActivity.class)
              .setData(selected)
              .addFlags(DocumentAccess.grantedFlags(this, selected)));
    }
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    export.save(state);
    state.putBoolean("focus", window.hidden());
    state.putParcelableArrayList("history", new java.util.ArrayList<>(history));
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
    focusPage = -1;
    focusBounds = null;
    linkPoint = null;
    view.selectText(false);
    if (tools != null) tools.navigated();
    ready = false;
    renderViewport();
  }

  @Override
  public void viewportChanged() {
    if (view.getWidth() <= 0 || view.getHeight() <= 0) return;
    viewport = new android.util.Size(view.getWidth(), view.getHeight());
    if (openingImages != null) showOpening();
    else if (position != null && position.orient(view.getWidth(), view.getHeight())) render();
    else renderViewport();
  }

  private void renderViewport() {
    if (document == null || view.getWidth() == 0 || view.getHeight() == 0) return;
    int width = view.getWidth(), height = view.getHeight();
    if (position.orient(width, height)) ready = false;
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
    view.direction(rightToLeft());
    previous.setText(rightToLeft() ? "›" : "‹");
    next.setText(rightToLeft() ? "‹" : "›");
    returnButton.setVisibility(
        history.isEmpty() ? android.view.View.GONE : android.view.View.VISIBLE);
    if (ready) view.show(first, images, view.zoom(), view.x(), view.y(), view.fitsPage());
    else view.show(first, images, position.zoom, position.x, position.y, position.fitPage);
    ready = true;
    if (focusPage >= first && focusPage < last) {
      view.focusPage(focusPage, linkPoint);
      linkPoint = null;
      if (focusBounds != null) view.highlight(focusPage, focusBounds);
      focusPage = -1;
      focusBounds = null;
    }
    updatePageLabel();
    if (tools != null) tools.visible(first, last);
    String description = "Page " + status.getText();
    for (int i = 0; i < images.length; i++) {
      if (images[i].bitmap == null)
        description += " · Page " + (first + i + 1) + " could not be read";
    }
    view.setContentDescription(description);
    moved();
  }

  @Override
  public void styleChanged(ReadingStyle style) {
    view.setBackgroundColor(style.theme() == ReadingStyle.LIGHT ? 0xffdeded8 : style.paper());
  }

  @Override
  public void toggleControls() {
    if (document != null) window.toggle();
  }

  @Override
  public boolean dispatchKeyEvent(android.view.KeyEvent event) {
    if (event.getKeyCode() == android.view.KeyEvent.KEYCODE_ESCAPE
        && view != null
        && view.isSelecting()) {
      if (event.getAction() == android.view.KeyEvent.ACTION_UP) view.selectText(false);
      return true;
    }
    if (window != null && window.key(event, document != null)) return true;
    return super.dispatchKeyEvent(event);
  }

  @Override
  public void onBackPressed() {
    if (view != null && view.isSelecting()) view.selectText(false);
    else if (window != null && window.hidden()) window.toggle();
    else if (!history.isEmpty()) back();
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

  void updatePageLabel() {
    if (!ready || position == null) return;
    int first = position.start(), last = position.end(), page = position.page;
    String label = tools == null ? "" : tools.label(page);
    String suffix =
        label.isEmpty() || label.equals(String.valueOf(page + 1)) ? "" : " · Printed " + label;
    status.setText(
        (first + 1) + (last > first + 1 ? "–" + last : "") + " of " + position.count + suffix);
  }

  @Override
  public void pageTap(int page, float[] point, Runnable miss) {
    if (tools == null) miss.run();
    else if (ready) tools.link(page, point, miss);
  }

  void followLink(int page, org.json.JSONArray point) {
    goToPage(page + 1);
    if (point != null)
      linkPoint = new float[] {(float) point.optDouble(0), (float) point.optDouble(1)};
  }

  void goToPage(int number) {
    if (number < 1 || number > position.count) throw new IllegalArgumentException("Invalid page");
    if (history.size() == 64) history.removeFirst();
    history.addLast(position.snapshot());
    view.clearMatch();
    position.page = number - 1;
    position.resetPan();
    render();
    focusPage = position.page;
  }

  private void back() {
    if (history.isEmpty() || position == null) return;
    position.restore(history.removeLast());
    view.clearMatch();
    render();
  }

  @Override
  public boolean rightToLeft() {
    return tools == null && position != null && position.rtl;
  }

  private void layoutOptions() {
    boolean comic = tools == null;
    String[] choices =
        comic
            ? new String[] {"Two pages in landscape", "Pair pages 1 and 2", "Right-to-left reading"}
            : new String[] {"Two pages in landscape", "Pair pages 1 and 2"};
    boolean[] checked =
        comic
            ? new boolean[] {position.autoSpread, position.pairCover, position.rtl}
            : new boolean[] {position.autoSpread, position.pairCover};
    new AlertDialog.Builder(this)
        .setTitle("Page layout")
        .setMultiChoiceItems(
            choices,
            checked,
            (d, i, on) -> {
              if (i == 0) position.autoSpread = on;
              if (i == 1) position.pairCover = on;
              if (i == 2) position.rtl = on;
              position.resetPan();
              render();
            })
        .setPositiveButton("Done", null)
        .show();
  }

  private void bookmarks(boolean notes) {
    marks.show(
        notes,
        () -> {
          int first = position.start();
          java.util.function.IntConsumer add =
              page -> marks.add("Page " + (page + 1), new org.json.JSONArray().put(page), notes);
          if (position.end() - first == 1) add.accept(first);
          else
            new AlertDialog.Builder(this)
                .setTitle(notes ? "Note on which page?" : "Bookmark which page?")
                .setItems(
                    new String[] {"Page " + (first + 1), "Page " + (first + 2)},
                    (dialog, which) -> add.accept(first + which))
                .show();
        },
        target -> {
          goToPage(Math.max(1, Math.min(position.count, target.optInt(0) + 1)));
          org.json.JSONArray bounds = target.optJSONArray(1);
          if (bounds != null) focusBounds = SpreadView.rectangles(bounds);
        },
        this::exportNotes);
  }

  void highlight(int target, float[] bounds) {
    if (target < position.start() || target >= position.end()) return;
    if (ready) view.highlight(target, bounds);
    else {
      focusPage = target;
      focusBounds = bounds;
    }
  }

  @Override
  public void selectText(int page, float[] from, int last, float[] to) {
    if (tools != null) tools.select(page, from, last, to);
  }

  private void drawRegion() {
    view.drawRegion();
    Toast.makeText(this, "Drag a rectangle on the page", Toast.LENGTH_SHORT).show();
  }

  @Override
  public void selectRegion(int page, float[] bounds) {
    if (tools != null) tools.region(page, bounds, document.name, export, this::drawRegion);
  }

  void offerSelection(
      int page, String quote, org.json.JSONArray bounds, org.json.JSONArray facing) {
    if (page < position.start() || page >= position.end()) return;
    view.showSelection(page, bounds, facing);
    new AlertDialog.Builder(this)
        .setTitle("Selected PDF text")
        .setMessage(quote)
        .setPositiveButton(
            "Copy", (d, w) -> applySelection(page, PageActions.Action.COPY, quote, bounds, facing))
        .setNegativeButton(
            "Highlight",
            (d, w) -> applySelection(page, PageActions.Action.HIGHLIGHT, quote, bounds, facing))
        .setNeutralButton(
            "Add note",
            (d, w) -> applySelection(page, PageActions.Action.NOTE, quote, bounds, facing))
        .setOnDismissListener(d -> view.clearMatch())
        .show();
  }

  ReadingWindow readerWindow() {
    return window;
  }

  void editMetadata() {
    Uri before = getIntent().getData();
    MetadataEditor.open(
        this,
        worker,
        before,
        true,
        export,
        (updated, name) -> {
          if (!before.equals(getIntent().getData()) || document == null) return;
          setIntent(new Intent(getIntent()).setDataAndType(updated, getIntent().getType()));
          document.name = name;
        });
  }

  void saveMetadata() {
    export.metadata(worker, getIntent().getData(), document.name, true);
  }

  private void exportNotes() {
    java.util.function.Consumer<org.json.JSONArray> write =
        fields -> export.start(document.name, marks.markdown(document.name, fields, null));
    if (tools != null) tools.exportMetadata(write);
    else if (!document.deferredFields) write.accept(document.fields);
    else
      worker.execute(
          () -> {
            try {
              org.json.JSONArray fields = document.readComicDetails();
              runOnUiThread(
                  () -> {
                    if (!isFinishing() && !isDestroyed()) write.accept(fields);
                  });
            } catch (Exception e) {
              runOnUiThread(() -> error(e));
            }
          });
  }

  @Override
  public void openBook() {
    pick();
  }

  @Override
  public void findText() {
    stepSearch(0);
  }

  @Override
  public void stepSearch(int direction) {
    if (tools != null) tools.find(position.count, position.page, direction);
  }

  @Override
  public void readerBack() {
    back();
  }

  @Override
  public void goTo() {
    jump();
  }

  @Override
  public boolean adjustView(int key) {
    return view.adjustView(key);
  }

  @Override
  public void pageActions() {
    if (tools == null) {
      layoutOptions();
      return;
    }
    int first = position.start();
    if (position.end() - first == 1) {
      tools.actions(first);
      return;
    }
    new AlertDialog.Builder(this)
        .setTitle("Page actions")
        .setItems(
            new String[] {"Page " + (first + 1), "Page " + (first + 2)},
            (dialog, i) -> tools.actions(first + i))
        .setNegativeButton("Close", null)
        .show();
  }

  void applySelection(
      int page, PageActions.Action action, String quote, org.json.JSONArray bounds) {
    applySelection(page, action, quote, bounds, null);
  }

  private void applySelection(
      int page,
      PageActions.Action action,
      String quote,
      org.json.JSONArray bounds,
      org.json.JSONArray facing) {
    if (action == PageActions.Action.COPY) {
      java.util.function.Consumer<String> clipboard = window.copyPassage(quote);
      if (window.copyWithSource())
        tools.copySource(page, facing == null ? page : page + 1, document.name, clipboard);
      else clipboard.accept(null);
    } else
      marks.selection(
          new org.json.JSONArray().put(page).put(bounds).put(facing),
          quote,
          action == PageActions.Action.NOTE);
  }

  private void jump() {
    if (document == null) return;
    EditText input = new EditText(this);
    input.setInputType(tools == null ? InputType.TYPE_CLASS_NUMBER : InputType.TYPE_CLASS_TEXT);
    String label = tools == null ? "" : tools.label(position.page);
    input.setText(
        tools == null
            ? Integer.toString(position.page + 1)
            : label.isEmpty() ? "#" + (position.page + 1) : label);
    input.selectAll();
    new AlertDialog.Builder(this)
        .setTitle(
            tools == null
                ? "Page (1–" + position.count + ")"
                : "Printed label or file page (#1–#" + position.count + ")")
        .setView(input)
        .setPositiveButton(
            "Go",
            (d, w) -> {
              try {
                if (tools != null) {
                  tools.pageNumber(input.getText().toString());
                  return;
                }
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
  protected void onResume() {
    super.onResume();
    if (window != null) window.applyStyle();
  }

  @Override
  protected void onPause() {
    moved();
    super.onPause();
  }

  @Override
  protected void onDestroy() {
    ++ticket;
    if (marks != null) marks.close();
    if (tools != null) tools.close();
    FixedDocument old = document;
    if (old != null) worker.execute(old::close);
    worker.shutdown();
    super.onDestroy();
  }
}
