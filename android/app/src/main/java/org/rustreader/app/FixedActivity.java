package org.rustreader.app;

import android.app.*;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.KeyEvent;
import android.widget.*;
import java.util.concurrent.*;

public final class FixedActivity extends Activity
    implements Dictionary.Host, SpreadView.Listener, ReadingWindow.Listener {
  private ReadingWindow window;
  private Bookmarks marks;
  private FileExport export;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private FixedDocument document;
  MatchNavigation matchNavigation;
  private PdfTools tools;
  private SpreadView view;
  private TextView status;
  private ReaderToolbar toolbar;
  private Button find, returnButton, previous, next;
  private FixedPosition position;
  private volatile int ticket;
  private boolean ready;
  private int focusPage = -1;
  private Float layoutFraction;
  private boolean landAtBottom;
  private float[] focusBounds, linkPoint, focusFacing;
  private final java.util.ArrayDeque<Bundle> history = new java.util.ArrayDeque<>();
  private java.util.function.Consumer<org.json.JSONArray> updateFields;
  private boolean inspectingComic;
  private volatile android.util.Size viewport;
  private FixedDocument.PageImage[] openingImages;
  private android.util.Size openingSize;

  private LibraryPlace libraryPlace;
  private CloudBrowser cloud;
  private Dictionary dictionary;

  public Dictionary dictionary() {
    return dictionary;
  }

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    dictionary = new Dictionary(this);
    cloud = new CloudBrowser(this, this::openBook);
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
    toolbar = new ReaderToolbar(this);
    root.addView(toolbar);
    toolbar.add("Navigate", "Navigate", 2, this::navigate);
    find = toolbar.add("Find", "Find", 0, this::findText);
    toolbar.add("View", "View", 1, this::viewOptions);
    toolbar.available(find, false);
    toolbar.more(this::more);
    view = new SpreadView(this, this);
    root.addView(view, new LinearLayout.LayoutParams(-1, 0, 1));
    matchNavigation = new MatchNavigation(this, this::stepSearch);
    root.addView(matchNavigation);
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
    status.setFocusable(true);
    next = button(bottom, "›", () -> turn(true));
    next.setContentDescription("Next page");
    setContentView(root);
    window = new ReadingWindow(this, toolbar, bottom, view, this);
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
              restored.renderStart(),
              restored.renderEnd(),
              Math.max(1, size.getWidth()),
              Math.max(1, size.getHeight()),
              restored.zoom,
              restored.fitPage,
              restored.continuous);
      final FixedDocument.PageImage[] display =
          restored.crop
              ? opened.cropped(restored.renderStart(), images, restored.cropPadding)
              : images;
      final FixedDocument book = opened;
      runOnUiThread(
          () -> {
            if (isDestroyed() || isFinishing()) {
              book.close();
              return;
            }
            // Only a successfully decoded document may replace the launcher’s
            // last book. An expired grant or corrupt download is recoverable.
            RecentBooks.opened(this, uri, book.identity, book.name, book.node);
            document = book;
            toolbar.title(BookDetails.title(book.fields, book.name));
            position = restored;
            marks =
                new Bookmarks(this, book.identity, worker, () -> view.highlights(marks.entries()));
            marks.refresh();
            window.style.open(Positions.book(this, book.identity));
            android.os.ParcelFileDescriptor textFd = book.takeTextDescriptor();
            if (textFd != null) {
              tools = new PdfTools(this, textFd, book.identity);
              toolbar.available(find, true);
              view.enableTextSelection();
            }
            openingImages = display;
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
    boolean refine =
        openingSize.getWidth() != view.getWidth()
            || (position.fitPage && openingSize.getHeight() != view.getHeight());
    showPages(position.renderStart(), position.renderEnd(), images, !refine);
    if (refine) renderViewport();
  }

  void metadataReady(org.json.JSONArray fields) {
    if (document == null) return;
    document.fields = fields;
    toolbar.title(BookDetails.title(fields, document.name));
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
                      metadataReady(fields);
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

  private void openBook(Uri uri) {
    startActivity(
        new Intent(this, ReaderActivity.class)
            .setData(uri)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .addFlags(DocumentAccess.grantedFlags(this, uri)));
    finish();
  }

  private void pick() {
    startActivityForResult(DocumentAccess.picker(), 1);
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == LibraryPlace.IMPORT || request == LibraryPlace.EXPORT) {
      if (libraryPlace != null && result == RESULT_OK && data != null)
        libraryPlace.finish(request == LibraryPlace.IMPORT, data.getData());
      libraryPlace = null;
      return;
    }
    if (request == Dictionary.PICK) {
      if (result == RESULT_OK) dictionary.picked(data);
      return;
    }
    if (request == CloudBrowser.EDITED_BOOK) {
      cloud.editedBook(result == RESULT_OK ? data : null);
      return;
    }
    if (request == CloudBrowser.TREE) {
      if (result == RESULT_OK) cloud.destination(data);
      return;
    }
    if (request == FileExport.REQUEST) {
      export.finish(
          result == RESULT_OK && data != null ? data.getData() : null, getIntent().getData());
      return;
    }
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null) {
      Uri selected = data.getData();
      DocumentAccess.retain(this, selected);
      openBook(selected);
    }
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    export.save(state);
    state.putBoolean("focus", window.hidden());
    state.putParcelableArrayList("history", new java.util.ArrayList<>(history));
  }

  void setLayout(int index) {
    if (position == null) return;
    Float fraction = ready ? Float.valueOf(view.pageFraction(position.page)) : layoutFraction;
    position.continuous = index == 2;
    position.autoSpread = index == 3;
    position.spread = index == 1 || (position.autoSpread && view.getWidth() > view.getHeight());
    render();
    layoutFraction = fraction;
  }

  private void setAutoCrop(boolean enabled) {
    position.crop = enabled;
    position.fitPage = !enabled;
    position.zoom = 1;
    position.resetPan();
    render();
  }

  private void viewOptions() {
    if (position == null) return;
    java.util.LinkedHashMap<String, Runnable> items = new java.util.LinkedHashMap<>();
    String[] layouts = {
      "Single page", "Facing pages", "Continuous vertical", "Facing pages in landscape"
    };
    int layout = position.continuous ? 2 : position.autoSpread ? 3 : position.spread ? 1 : 0;
    for (int i = 0; i < layouts.length; i++) {
      final int choice = i;
      items.put((layout == i ? "✓ " : "") + layouts[i], () -> setLayout(choice));
    }
    items.put((position.crop ? "✓ " : "") + "Auto-crop margins", () -> setAutoCrop(!position.crop));
    if (position.crop) {
      items.put("Show full page", () -> setAutoCrop(false));
      items.put(
          "Adjust margins…",
          () ->
              new AlertDialog.Builder(this)
                  .setTitle("Margin adjustment")
                  .setItems(
                      new String[] {"Trim more", "Automatic", "Add 5% margin", "Add 10% margin"},
                      (d, i) -> {
                        position.cropPadding = new float[] {-.04f, 0f, .05f, .10f}[i];
                        render();
                      })
                  .show());
    }
    items.put("Fit width", () -> view.fit(false));
    items.put("Fit page", () -> view.fit(true));
    items.put("Spread options", this::layoutOptions);
    items.put("Hide controls", window::toggle);
    toolbar.menu("View", items);
  }

  private void navigate() {
    if (position == null) return;
    java.util.LinkedHashMap<String, Runnable> items = new java.util.LinkedHashMap<>();
    items.put("Go to page", this::jump);
    if (tools != null) items.put("Contents", () -> tools.inspect(true, document.name));
    items.put(
        "Page thumbnails",
        () -> new PageThumbnails(this, document, worker, this::goToPage).show(position.page));
    items.put("Bookmarks", () -> bookmarks(false));
    items.put("Notes & highlights", () -> bookmarks(true));
    if (!history.isEmpty()) items.put("Back to reading position", this::back);
    toolbar.menu("Navigate", items);
  }

  private void details() {
    if (document == null) return;
    if (tools != null) tools.inspect(false, document.name);
    else inspectComic();
  }

  @Override
  public void exportRange() {
    if (tools != null && document != null)
      tools.range(position.start(), position.count, document.name, export);
  }

  int pageCount() {
    return position.count;
  }

  void clearTextMatch() {
    view.clearMatch();
  }

  private void extractContent() {
    if (tools == null || document == null) return;
    int first = position.start();
    if (position.end() == first + 1) {
      tools.extract(first, position.count, document.name, export);
      return;
    }
    new AlertDialog.Builder(this)
        .setTitle("Extract from page")
        .setItems(
            new String[] {"Page " + (first + 1), "Page " + (first + 2)},
            (dialog, index) -> tools.extract(first + index, position.count, document.name, export))
        .show();
  }

  private void libraryPlace(boolean loadPlace) {
    libraryPlace(loadPlace, false);
  }

  private void libraryPlace(boolean loadPlace, boolean sync) {
    prepareLibraryPlace();
    if (sync) libraryPlace.sync(cloud, loadPlace);
    else libraryPlace.pick(loadPlace);
  }

  private void prepareLibraryPlace() {
    prepareLibraryPlace(position.page);
  }

  private void prepareLibraryPlace(int selectedPage) {
    final FixedDocument book = document;
    final int here = selectedPage + 1;
    libraryPlace =
        new LibraryPlace(
            this,
            getIntent().getData(),
            book.identity,
            worker,
            new LibraryPlace.Point() {
              public boolean active() {
                return document == book && !isDestroyed();
              }

              public org.json.JSONObject current() throws Exception {
                return new org.json.JSONObject().put("kind", "page").put("page", here);
              }

              public Runnable resolve(org.json.JSONObject p) throws Exception {
                int page = p.getInt("page");
                if (!"page".equals(p.getString("kind")) || page < 1 || page > book.count)
                  throw new java.io.IOException("Page unavailable.");
                return () -> goToPage(page);
              }
            });
  }

  private void more() {
    java.util.LinkedHashMap<String, Runnable> items = new java.util.LinkedHashMap<>();
    items.put("Open book", this::pick);
    items.put("Recent books…", () -> RecentBooks.show(this, this::openBook));
    items.put("Open from Nextcloud…", cloud::browse);
    items.put("Upload edited book to Nextcloud…", cloud::sync);
    if (document != null) {
      items.put("Book details", this::details);
      if (tools != null) {
        items.put("Extract content", this::extractContent);
        items.put("Page actions", this::pageActions);
      }
    }
    items.put("Reading options", window::options);
    items.put("Keyboard controls", window::help);
    if (document != null && ready) {
      items.put("Forget Library pairing…", () -> LibraryPlace.forget(this, document.identity));
      if (getSharedPreferences("library-place-v1", 0).contains("unsent:" + document.identity)) {
        items.put(
            "Restore last unsent place",
            () -> {
              prepareLibraryPlace();
              libraryPlace.restoreUnsent();
            });
      }
      items.put("Pull synced Library place", () -> libraryPlace(true, true));
      items.put("Publish current Library place", () -> libraryPlace(false, true));
      items.put("Import Library reading place…", () -> libraryPlace(true));
      items.put("Export Library reading place…", () -> libraryPlace(false));
    }
    toolbar.showMore(items);
  }

  private Button button(LinearLayout row, String text, Runnable run) {
    Button b = ReadingWindow.control(this, text, run);
    row.addView(b);
    return b;
  }

  private void render() {
    landAtBottom = false;
    layoutFraction = null;
    focusPage = -1;
    focusBounds = null;
    focusFacing = null;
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
    view.viewportRasterPending();
    int width = view.getWidth(), height = view.getHeight();
    if (position.orient(width, height)) ready = false;
    float level = position.zoom;
    boolean fit = position.fitPage;
    int id = ++ticket, first = position.renderStart(), last = position.renderEnd();
    boolean crop = position.crop;
    float padding = position.cropPadding;
    boolean continuous = position.continuous;
    FixedDocument doc = document;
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
            FixedDocument.PageImage[] images =
                doc.render(first, last, width, height, level, fit, continuous);
            final FixedDocument.PageImage[] display =
                crop ? doc.cropped(first, images, padding) : images;
            runOnUiThread(
                () -> {
                  if (id != ticket || isDestroyed()) return;
                  showPages(first, last, display, true);
                });
          } catch (Exception e) {
            runOnUiThread(
                () -> {
                  if (id == ticket) error(e);
                });
          }
        });
  }

  private void showPages(
      int first, int last, FixedDocument.PageImage[] images, boolean finalRaster) {
    view.direction(rightToLeft());
    previous.setText(rightToLeft() ? "›" : "‹");
    next.setText(rightToLeft() ? "‹" : "›");
    returnButton.setVisibility(
        history.isEmpty() ? android.view.View.GONE : android.view.View.VISIBLE);
    if (ready)
      view.show(
          first,
          images,
          view.zoom(),
          view.x(),
          view.y(),
          view.fitsPage(),
          position.continuous,
          position.page,
          finalRaster);
    else
      view.show(
          first,
          images,
          position.zoom,
          position.x,
          position.y,
          position.fitPage,
          position.continuous,
          position.page,
          finalRaster);
    if (landAtBottom) {
      view.alignBottom();
      landAtBottom = false;
    } else if (layoutFraction != null) {
      view.alignPage(position.page, layoutFraction);
      layoutFraction = null;
    }
    ready = true;
    if (focusPage >= first && focusPage < last) {
      view.focusPage(focusPage, linkPoint);
      linkPoint = null;
      if (focusBounds != null) view.highlight(focusPage, focusBounds, focusFacing);
      focusPage = -1;
      focusBounds = null;
      focusFacing = null;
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

  @Override
  public void wheelTurn(boolean forward) {
    if (!ready) return;
    int previousPage = position.page;
    turn(forward);
    landAtBottom = !forward && position.page != previousPage;
  }

  void updatePageLabel() {
    if (!ready || position == null) return;
    int first = position.start(), last = position.end(), page = position.page;
    String label = tools == null ? "" : tools.label(page);
    String suffix =
        label.isEmpty() || label.equals(String.valueOf(page + 1)) ? "" : " · Printed " + label;
    status.setContentDescription("Go to page, " + (page + 1) + " of " + position.count);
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
            ? new String[] {"Pair pages 1 and 2", "Right-to-left reading"}
            : new String[] {"Pair pages 1 and 2"};
    boolean[] checked =
        comic
            ? new boolean[] {position.pairCover, position.rtl}
            : new boolean[] {position.pairCover};
    new AlertDialog.Builder(this)
        .setTitle("Spread options")
        .setMultiChoiceItems(
            choices,
            checked,
            (d, i, on) -> {
              if (i == 0) position.pairCover = on;
              if (i == 1) position.rtl = on;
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

  void highlight(int target, float[] bounds, float[] facing) {
    if (target < position.renderStart() || target >= position.renderEnd()) return;
    if (ready) view.highlight(target, bounds, facing);
    else {
      focusPage = target;
      focusBounds = bounds;
      focusFacing = facing;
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
    if (tools != null)
      tools.region(page, bounds, view.visiblePage(page), document.name, export, this::drawRegion);
  }

  void offerSelection(
      int page, String quote, org.json.JSONArray bounds, org.json.JSONArray facing) {
    if (page < position.renderStart() || page >= position.renderEnd()) return;
    view.showSelection(page, bounds, facing);
    if (view.offerDirect(
        () -> applySelection(page, PageActions.Action.COPY, quote, bounds, facing),
        () -> applySelection(page, PageActions.Action.HIGHLIGHT, quote, bounds, facing),
        () -> applySelection(page, PageActions.Action.NOTE, quote, bounds, facing),
        () -> tools.findSelection(quote),
        () -> Dictionary.show(this, quote),
        () -> applySelection(page, PageActions.Action.LINKED_NOTE, quote, bounds, facing))) return;
    Button find = new Button(this);
    find.setText("Find in book");
    LinearLayout actions = new LinearLayout(this);
    actions.addView(find);
    button(actions, "Look up", () -> Dictionary.show(this, quote));
    Button send = new Button(this);
    send.setText("Send to Library note…");
    actions.addView(send);
    AlertDialog dialog =
        new AlertDialog.Builder(this)
            .setTitle("Selected PDF text")
            .setMessage(quote)
            .setView(actions)
            .setPositiveButton(
                "Copy",
                (d, w) -> applySelection(page, PageActions.Action.COPY, quote, bounds, facing))
            .setNegativeButton(
                "Highlight",
                (d, w) -> applySelection(page, PageActions.Action.HIGHLIGHT, quote, bounds, facing))
            .setNeutralButton(
                "Add note",
                (d, w) -> applySelection(page, PageActions.Action.NOTE, quote, bounds, facing))
            .setOnDismissListener(d -> view.clearMatch())
            .create();
    Runnable search =
        () -> {
          dialog.dismiss();
          if (tools != null) tools.findSelection(quote);
        };
    find.setOnClickListener(v -> search.run());
    send.setOnClickListener(
        v -> {
          dialog.dismiss();
          applySelection(page, PageActions.Action.LINKED_NOTE, quote, bounds, facing);
        });
    dialog.setOnKeyListener(
        (d, key, event) -> {
          if (key != KeyEvent.KEYCODE_F || !event.isCtrlPressed()) return false;
          if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0)
            search.run();
          return true;
        });
    dialog.show();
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
          toolbar.title(BookDetails.title(document.fields, name));
        });
  }

  void saveMetadata() {
    export.metadata(worker, getIntent().getData(), document.name, true);
  }

  private void exportNotes() {
    if (tools == null) {
      exportMarkdown();
      return;
    }
    new AlertDialog.Builder(this)
        .setTitle("Export notes and highlights")
        .setItems(
            new String[] {"Save annotated PDF copy…", "Export Markdown…"},
            (d, i) -> {
              if (i == 1) exportMarkdown();
              else exportAnnotated();
            })
        .show();
  }

  private void exportAnnotated() {
    org.json.JSONArray notes = new org.json.JSONArray();
    try {
      for (Bookmarks.Entry mark : marks.entries()) {
        if (!mark.annotated()) continue;
        int page = mark.place.getInt(0);
        for (int i = 0; i < 2; i++) {
          org.json.JSONArray boxes = mark.place.optJSONArray(i + 1);
          if (i == 1 && (boxes == null || boxes.length() == 0)) continue;
          notes.put(
              new org.json.JSONObject()
                  .put("page", page + i)
                  .put("boxes", boxes == null ? new org.json.JSONArray() : boxes)
                  .put("contents", mark.note.isEmpty() ? mark.quote : mark.note));
        }
      }
    } catch (org.json.JSONException e) {
      error(e);
      return;
    }
    Uri original = getIntent().getData();
    export.editedCopy(
        worker,
        FileExport.name(document.name, "annotated"),
        original,
        target -> {
          try (android.os.ParcelFileDescriptor fd = DocumentAccess.open(this, original)) {
            Native.annotatedCopy(
                fd.getFd(),
                new java.io.File(getApplicationInfo().nativeLibraryDir, "libpdfium.so").getPath(),
                notes.toString(),
                target.getPath());
            return "pdf";
          }
        },
        done -> {});
  }

  private void exportMarkdown() {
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
    if (tools != null) tools.find(position.count, position.page, direction, document.name);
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
    if (action == PageActions.Action.LINKED_NOTE) {
      prepareLibraryPlace(page);
      new LibraryNote(libraryPlace, cloud, quote).choose();
    } else if (action == PageActions.Action.COPY) {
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
    int page = position.page;
    if (position.continuous) position.page = view.anchorPage();
    position.save(view);
    if (position.page != page) {
      updatePageLabel();
      renderViewport();
    }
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
    export.cancelRange();
    ++ticket;
    if (marks != null) marks.close();
    if (tools != null) tools.close();
    FixedDocument old = document;
    if (old != null) worker.execute(old::close);
    worker.shutdown();
    if (cloud != null) cloud.close();
    super.onDestroy();
  }
}
