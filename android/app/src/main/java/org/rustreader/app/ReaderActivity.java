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
import org.json.*;

public final class ReaderActivity extends Activity
    implements Dictionary.Host, ReadingPage.Listener, ReadingWindow.Listener {
  private MatchNavigation matchNavigation;
  private EpubNarration narration;
  private ReadingWindow window;
  private ReaderToolbar toolbar;
  private Button openBook;
  private EpubSelection extended;
  private BookSearch search = new BookSearch();
  private Bookmarks marks;
  private FileExport export;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private ReadingPage page;
  private TextView status;
  private Button returnButton;
  private SharedPreferences prefs, position;
  private Uri uri;
  private String identity, displayName;
  private long book;
  private long[] progressIndex;
  private JSONArray chapters, fields, contents;
  private int chapter, font;
  private volatile int generation, figureRequest;
  private boolean loading, restoreAccessiblePlace;
  private final java.util.ArrayDeque<int[]> history = new java.util.ArrayDeque<>();
  private final ArrayList<Button> controls = new ArrayList<>();

  private final BookActions bookActions = new BookActions();
  private LibraryPlace libraryPlace;
  private CloudBrowser cloud;
  private Dictionary dictionary;
  private int nextMatchChapter = -1, nextMatchEnd;

  public Dictionary dictionary() {
    return dictionary;
  }

  @Override
  public void onCreate(Bundle saved) {
    super.onCreate(saved);
    narration =
        new EpubNarration(
            this,
            new EpubNarration.Listener() {
              public void sentence(int offset) {
                page.revealSentence(offset);
                position
                    .edit()
                    .putString("speechSpine", chapters.optJSONArray(chapter).optString(0))
                    .putInt("speechOffset", offset)
                    .apply();
              }

              public void nextChapter() {
                if (chapter + 1 < chapters.length()) loadNarrated(chapter + 1, 0);
                else {
                  position.edit().remove("speechSpine").remove("speechOffset").apply();
                  narration.pause();
                }
              }
            });
    dictionary = new Dictionary(this);
    cloud = new CloudBrowser(this, this::open);
    export = new FileExport(this, saved);
    DocumentAccess.cleanStaleCopies(this);
    prefs = Positions.app(this);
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
    toolbar = new ReaderToolbar(this);
    Button open = toolbar.add("Open", "Open book", 3, this::pick);
    controls.add(toolbar.add("Navigate", "Navigate", 2, this::navigate));
    controls.add(toolbar.add("Find", "Find", 0, this::findInBook));
    controls.add(toolbar.add("View", "View", 1, this::typeSize));
    openBook = open;
    toolbar.more(this::more);
    root.addView(toolbar);
    page = new ReadingPage(this, this);
    root.addView(page, new LinearLayout.LayoutParams(-1, 0, 1));
    Button cancelSelection = new Button(this);
    extended = new EpubSelection(this, cancelSelection);
    root.addView(cancelSelection);
    matchNavigation = new MatchNavigation(this, this::stepSearch);
    root.addView(matchNavigation);
    LinearLayout footer = new LinearLayout(this);
    returnButton = button(footer, "Back", this::returnToPlace);
    returnButton.setContentDescription("Back to reading position");
    controls.add(returnButton);
    Button previousPage = button(footer, "‹", () -> turn(false));
    previousPage.setContentDescription("Previous page");
    controls.add(previousPage);
    status = new TextView(this);
    status.setGravity(Gravity.CENTER);
    status.setOnClickListener(
        v -> {
          if (book != 0 && !loading) contents();
        });
    status.setFocusable(true);
    footer.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
    Button next = button(footer, "›", () -> turn(true));
    next.setContentDescription("Next page");
    controls.add(next);
    root.addView(footer);
    setContentView(root);
    window = new ReadingWindow(this, toolbar, footer, page, this);
    setReady(false);
    status.setText("Open an EPUB, PDF, comic or Markdown file");
    Uri initial = saved == null ? null : saved.getParcelable("uri");
    if (initial == null) initial = getIntent().getData();
    if (initial != null && "rustreader".equals(initial.getScheme())) {
      cloud.fileLink(initial.toString());
      return;
    }
    if (initial == null && prefs.contains("last")) {
      initial = Uri.parse(prefs.getString("last", ""));
      if (RecentBooks.restore(this, initial, this::open)) return;
    }
    if (saved != null && initial != null && initial.equals(saved.getParcelable("uri"))) {
      int[] back = saved.getIntArray("back");
      if (back != null)
        for (int i = 0; i + 2 < back.length; i += 3)
          history.addLast(new int[] {back[i], back[i + 1], back[i + 2]});
      if (saved.getBoolean("focus")) window.toggle();
    }
    if (initial != null) {
      Uri readable = DocumentAccess.readableHandle(this, initial);
      if (readable != null) open(readable);
      else {
        final Uri previous = initial;
        status.setText("Select the book again to restore your place");
        new AlertDialog.Builder(this)
            .setTitle("File access expired")
            .setMessage("Select the book again to return to your saved place.")
            .setPositiveButton(
                "Open",
                (dialog, which) -> startActivityForResult(DocumentAccess.picker(previous), 1))
            .setNegativeButton("Cancel", null)
            .show();
      }
    }
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    setIntent(intent);
    Uri selected = intent.getData();
    if (selected != null && "rustreader".equals(selected.getScheme()))
      cloud.fileLink(selected.toString());
    else if (selected != null) open(selected);
  }

  private Button button(LinearLayout row, String label, Runnable action) {
    Button b = ReadingWindow.control(this, label, action);
    row.addView(b);
    return b;
  }

  private void setReady(boolean ready) {
    toolbar.available(openBook, !ready && book == 0);
    for (Button b : controls) b.setEnabled(ready);
    returnButton.setVisibility(history.isEmpty() ? View.GONE : View.VISIBLE);
  }

  private boolean markdown;
  private String imageFolderFor;

  private void pick() {
    startActivityForResult(DocumentAccess.picker(), 1);
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == MarkdownImages.PICK_FOLDER) {
      if (result == RESULT_OK
          && data != null
          && data.getData() != null
          && markdown
          && identity.equals(imageFolderFor)) {
        MarkdownImages.remember(this, position, data.getData());
        open(uri);
      }
      imageFolderFor = null;
      return;
    }
    if (bookActions.finish(request, result, data, uri, dictionary, cloud, export)) return;
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null)
      open(data.getData());
  }

  private void save() {
    if (book != 0 && !loading && uri != null) {
      position
          .edit()
          .putString("spine", chapters.optJSONArray(chapter).optString(0))
          .putInt("offset", page.anchor())
          .putInt("figure", page.figure())
          .putInt("font", font)
          .apply();
    }
  }

  @Override
  protected void onResume() {
    super.onResume();
    if (window != null) window.applyStyle();
  }

  @Override
  protected void onPause() {
    narration.pause();
    save();
    super.onPause();
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    export.save(state);
    state.putParcelable("uri", uri);
    state.putBoolean("focus", window.hidden());
    int[] back = new int[history.size() * 3];
    int i = 0;
    for (int[] saved : history) {
      System.arraycopy(saved, 0, back, i, 3);
      i += 3;
    }
    state.putIntArray("back", back);
  }

  private static void release(long handle) {
    if (handle != 0) Native.close(handle);
  }

  private void open(Uri selected) {
    narration.pause();
    matchNavigation.hide();
    export.cancelRange();
    nextMatchChapter = -1;
    save();
    int token = ++generation;
    loading = true;
    setReady(false);
    status.setText("Opening…");
    DocumentAccess.retain(this, selected);
    worker.execute(
        () -> {
          long handle = 0;
          try {
            String name = DocumentAccess.name(this, selected);
            String kind = DocumentAccess.kind(this, selected, name);
            boolean isMarkdown = "markdown".equals(kind);
            if (!isMarkdown && !"epub".equals(kind)) {
              runOnUiThread(
                  () -> {
                    if (token != generation) return;
                    loading = false;
                    setReady(book != 0);
                    status.setText(book == 0 ? "Open a book" : "Return to your EPUB");
                    startActivity(
                        new Intent(this, FixedActivity.class)
                            .putExtra("libraryResume", cloud.takeResume(selected))
                            .setData(selected)
                            .addFlags(DocumentAccess.grantedFlags(this, selected)));
                  });
              return;
            }
            final String key, node;
            try (ParcelFileDescriptor fd = DocumentAccess.open(this, selected)) {
              key = DocumentAccess.positionKey(this, selected, fd);
              node = DocumentAccess.node(fd);
              String scratch = getCacheDir().getAbsolutePath();
              handle =
                  isMarkdown
                      ? Native.openMarkdown(
                          fd.getFd(),
                          name,
                          scratch,
                          new MarkdownImages(this, selected, Positions.book(this, key)))
                      : Native.open(fd.getFd(), key, scratch);
            }
            final SharedPreferences restored = Positions.book(this, key);
            JSONObject outline = new JSONObject(Native.outline(handle));
            final long opened = handle;
            runOnUiThread(
                () -> {
                  if (token != generation) {
                    release(opened);
                    return;
                  }
                  if (uri != null && !key.equals(identity)) history.clear();
                  release(book);
                  book = opened;
                  search = new BookSearch();
                  extended.clear();
                  progressIndex = null;
                  uri = selected;
                  identity = key;
                  displayName = name;
                  markdown = isMarkdown;
                  position = restored;
                  if (marks != null) marks.close();
                  marks = new Bookmarks(this, key, worker, this::updateHighlights);
                  RecentBooks.opened(this, selected, key, name, node);
                  chapters = outline.optJSONArray("chapters");
                  contents = outline.optJSONArray("contents");
                  fields = outline.optJSONArray("fields");
                  toolbar.title(bookTitle());
                  String spine = position.getString("spine", "");
                  int target = 0;
                  for (int i = 0; i < chapters.length(); i++)
                    if (chapters.optJSONArray(i).optString(0).equals(spine)) {
                      target = i;
                      break;
                    }
                  window.style.open(position);
                  load(
                      target,
                      position.getInt("offset", 0),
                      position.getInt("figure", -1),
                      position.contains("offset") ? 0 : 1);
                  worker.execute(
                      () -> {
                        try {
                          long[] index = Native.progressIndex(opened);
                          runOnUiThread(
                              () -> {
                                if (book == opened && !isDestroyed()) {
                                  progressIndex = index;
                                  if (!loading) page.refreshStatus();
                                }
                              });
                        } catch (IOException ignored) {
                          // A replaced book can close before its index is ready.
                        }
                      });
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
    load(target, anchor, figure, direction, fragment, -1);
  }

  private void load(
      int target, int anchor, int figure, int direction, String fragment, int matchEnd) {
    narration.pause();
    load(target, anchor, figure, direction, fragment, matchEnd, false);
  }

  private void loadNarrated(int target, int offset) {
    load(target, offset, -1, 0, "", -1, true);
  }

  private void load(
      int target,
      int anchor,
      int figure,
      int direction,
      String fragment,
      int matchEnd,
      boolean narrate) {
    if (target < 0 || target >= chapters.length()) return;
    boolean restoringLink = restoreAccessiblePlace;
    restoreAccessiblePlace = false;
    int token = ++generation;
    final long handle = book;
    loading = true;
    setReady(false);
    status.setText("Opening chapter…");
    worker.execute(
        () -> {
          ChapterText parsed;
          boolean readable = true;
          try {
            String text = Native.readChapter(handle, target, fragment);
            parsed = new ChapterText(text, new JSONObject(Native.figures(handle)));
          } catch (IOException | JSONException e) {
            readable = false;
            parsed = new ChapterText("Could not display this chapter: " + e.getMessage());
          }
          final ChapterText result = parsed;
          final boolean canSpeak = readable;
          final int destination = fragment.isEmpty() ? anchor : result.anchor;
          runOnUiThread(
              () -> {
                if (token == generation) {
                  chapter = target;
                  loading = false;
                  setReady(true);
                  page.show(result, destination, figure, direction, font);
                  String resume = cloud.takeResume(uri);
                  if (resume != null) {
                    prepareLibraryPlace(target, destination);
                    libraryPlace.sync(cloud, true, resume);
                  }
                  if (target == nextMatchChapter && matchEnd < 0) page.highlight(0, nextMatchEnd);
                  else page.highlight(destination, matchEnd);
                  if (!fragment.isEmpty() || restoringLink) page.focusPassage();
                  updateHighlights();
                  marks.refresh();
                  save();
                  if (narrate && narration.active()) {
                    if (canSpeak)
                      narration.chapter(result.text.toString(), speechLanguage(), destination);
                    else narration.pause();
                  }
                }
              });
        });
  }

  @Override
  public void illustrationChanged(int index) {
    requestImage(index, false);
  }

  @Override
  public void inlineIllustration(int index) {
    requestImage(index, true);
  }

  private void requestImage(int index, boolean inline) {
    int token = inline ? generation : ++figureRequest;
    if (index < 0 || book == 0) return;
    final int location = chapter;
    final long handle = book;
    worker.execute(
        () -> {
          if (token != (inline ? generation : figureRequest)) return;
          try {
            byte[] bytes = Native.figure(handle, location, index);
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
            if (options.outWidth <= 0 || options.outHeight <= 0)
              throw new IOException("Unsupported illustration");
            options.inJustDecodeBounds = false;
            options.inSampleSize = 1;
            while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize
                > (inline ? 1024 : 2560)) options.inSampleSize *= 2;
            Bitmap image = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
            if (image == null) throw new IOException("Could not decode illustration");
            runOnUiThread(
                () -> {
                  if (inline && token == generation) page.inlineResult(index, image);
                  else if (!inline && token == figureRequest) page.imageResult(image, null);
                });
          } catch (IOException e) {
            runOnUiThread(
                () -> {
                  if (inline && token == generation) page.inlineResult(index, null);
                  else if (!inline && token == figureRequest)
                    page.imageResult(null, e.getMessage());
                });
          }
        });
  }

  @Override
  public void turn(boolean forward) {
    if (loading || book == 0) return;
    narration.pause();
    if (page.step(forward)) {
      save();
      return;
    }
    if (forward && chapter + 1 == chapters.length()) {
      page.endOfBook();
      save();
      return;
    }
    load(chapter + (forward ? 1 : -1), forward ? 0 : Integer.MAX_VALUE);
  }

  @Override
  public void pageChanged(int number, int total) {
    if (status != null && chapters != null) {
      int percent = page.chapterPercent();
      String progress = percent >= 0 ? percent + "% of chapter" : number + "/" + total;
      if (progressIndex != null && chapter + 1 < progressIndex.length) {
        long start = progressIndex[chapter], end = progressIndex[chapter + 1];
        double at = start + (end - start) * page.chapterFraction();
        int bookPercent = (int) Math.floor(100 * at / progressIndex[progressIndex.length - 1]);
        progress += " · " + bookPercent + "% of book";
      }
      status.setText("Chapter " + (chapter + 1) + " of " + chapters.length() + " · " + progress);
    }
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
              remember();
              load(entry.optInt(0), 0, -1, fragment.isEmpty() ? 1 : 0, fragment);
            })
        .show();
  }

  private void typeSize() {
    window.style.options(true);
  }

  void setFontSize(int value) {
    window.style.setSize(value);
  }

  @Override
  public void styleChanged(ReadingStyle style) {
    font = style.size();
    page.applyStyle(style);
    save();
  }

  @Override
  public void toggleControls() {
    if (book != 0 && !loading) window.toggle();
  }

  @Override
  public boolean dispatchKeyEvent(KeyEvent event) {
    if (event.getKeyCode() == KeyEvent.KEYCODE_ESCAPE && extended != null && extended.active()) {
      if (event.getAction() == KeyEvent.ACTION_UP) extended.clear();
      return true;
    }
    if (window != null && window.key(event, book != 0 && !loading)) return true;
    return super.dispatchKeyEvent(event);
  }

  @Override
  public void follow(ChapterText.Link link) {
    if (loading || book == 0) return;
    remember();
    restoreAccessiblePlace = true;
    load(link.chapter, 0, -1, link.fragment.isEmpty() ? 1 : 0, link.fragment);
  }

  private void remember() {
    if (history.size() == 64) history.removeFirst();
    history.addLast(new int[] {chapter, page.anchor(), page.figure()});
  }

  private void updateHighlights() {
    if (book != 0 && !loading)
      page.highlights(marks.entries(), chapters.optJSONArray(chapter).optString(0));
  }

  private JSONArray place(int offset, int figure) {
    JSONArray section = chapters.optJSONArray(chapter);
    return new JSONArray()
        .put(section.optString(0))
        .put(offset)
        .put(figure)
        .put(page.reference(section.optString(1), offset, figure));
  }

  @Override
  public String extendAction() {
    return extended.action();
  }

  @Override
  public void extend(int start, int end) {
    if (loading || book == 0) return;
    long id = book;
    extended.select(
        chapter,
        start,
        end,
        worker,
        id,
        displayName,
        marks,
        window,
        (spine, offset, text) -> {
          for (int i = 0; i < chapters.length(); i++) {
            if (chapters.optJSONArray(i).optString(0).equals(spine)) {
              linkedNote(i, offset, text);
              return;
            }
          }
        },
        () -> book == id && !isFinishing() && !isDestroyed());
  }

  @Override
  public void copy(int start, int end, String quote) {
    java.util.function.Consumer<String> clipboard = window.copyPassage(quote);
    if (!window.copyWithSource()) {
      clipboard.accept(null);
      return;
    }
    if (loading || book == 0) return;
    int token = generation, section = chapter;
    int readerPage = page.readerPageInChapter(), paragraph = page.paragraph(start);
    long handle = book;
    String filename = displayName;
    worker.execute(
        () -> {
          try {
            String source =
                Native.epubSource(handle, section, start, end, readerPage, paragraph, filename);
            runOnUiThread(
                () -> {
                  if (handle == book) clipboard.accept(source);
                });
          } catch (java.io.IOException e) {
            runOnUiThread(
                () -> {
                  if (token == generation)
                    Toast.makeText(this, e.getMessage(), Toast.LENGTH_LONG).show();
                });
          }
        });
  }

  @Override
  public void annotate(int offset, String quote, boolean note) {
    if (loading || book == 0) return;
    marks.selection(place(offset, -1), quote, note);
  }

  private void bookmarks(boolean notes) {
    marks.show(
        notes,
        () ->
            marks.add(
                page.bookmarkLabel("Chapter " + (chapter + 1)),
                place(page.anchor(), page.figure()),
                notes),
        target -> {
          for (int i = 0; i < chapters.length(); i++) {
            if (chapters.optJSONArray(i).optString(0).equals(target.optString(0))) {
              remember();
              load(i, target.optInt(1), target.optInt(2, -1), 0);
              return;
            }
          }
          Toast.makeText(
                  this, "The bookmarked chapter is missing from this edition", Toast.LENGTH_LONG)
              .show();
        },
        () -> export.start(displayName, marks.markdown(displayName, fields, chapters)));
  }

  @Override
  public void onBackPressed() {
    if (extended != null && extended.active()) extended.clear();
    else if (window != null && window.hidden()) window.toggle();
    else if (!loading && !history.isEmpty()) returnToPlace();
    else super.onBackPressed();
  }

  private void returnToPlace() {
    if (history.isEmpty() || loading) return;
    int[] last = history.removeLast();
    restoreAccessiblePlace = true;
    load(last[0], last[1], last[2], 0);
  }

  @Override
  public void findSelection(String quote) {
    if (book != 0 && search.seed(this, quote)) findInBook();
  }

  private void findInBook() {
    stepSearch(0);
  }

  @Override
  public void stepSearch(int direction) {
    if (book == 0 || loading) return;
    long handle = book;
    int token = generation;
    search.open(
        this,
        worker,
        displayName,
        identity,
        "Chapter",
        chapters.length(),
        chapter,
        () -> generation == token,
        false,
        () -> handle,
        (section, start, end, nextEnd) -> {
          nextMatchChapter = nextEnd > 0 ? section + 1 : -1;
          nextMatchEnd = nextEnd;
          remember();
          load(section, start, -1, 0, "", end);
        },
        matchNavigation,
        direction);
  }

  private void editMetadata() {
    Uri before = uri;
    MetadataEditor.open(
        this,
        worker,
        before,
        false,
        export,
        (updated, name) -> {
          if (!before.equals(uri)) return;
          uri = updated;
          displayName = name;
          toolbar.title(bookTitle());
          if (before.toString().equals(prefs.getString("last", "")))
            prefs.edit().putString("last", updated.toString()).apply();
          setIntent(new Intent(getIntent()).setDataAndType(updated, getIntent().getType()));
        });
  }

  @Override
  public void exportRange() {
    if (book != 0) export.range(displayName, book, false, chapter, chapters.length(), window);
  }

  private void extractContent() {
    final long handle = book;
    final int section = chapter;
    String[] captions = page.captions();
    String[] items = new String[captions.length + 2];
    items[items.length - 1] = export.rangeAction(false);
    items[0] = "Save chapter text";
    for (int i = 0; i < captions.length; i++)
      items[i + 1] = "Save illustration " + (i + 1) + " · " + captions[i];
    new AlertDialog.Builder(this)
        .setTitle("Extract from chapter " + (section + 1))
        .setItems(
            items,
            (d, i) -> {
              if (i == items.length - 1) {
                exportRange();
                return;
              }
              String name = "Chapter " + (section + 1) + (i == 0 ? "" : " illustration " + i);
              export.extract(
                  worker,
                  FileExport.name(displayName, name),
                  file ->
                      Native.extractFile(handle, false, section, i - 1, file.getAbsolutePath()));
            })
        .setNegativeButton("Cancel", null)
        .show();
  }

  @Override
  public void openBook() {
    pick();
  }

  @Override
  public void findText() {
    findInBook();
  }

  @Override
  public void readerBack() {
    returnToPlace();
  }

  @Override
  public void pageActions() {
    if (!loading && book != 0) page.actions(this);
  }

  @Override
  public void goTo() {
    contents();
  }

  private String bookTitle() {
    return BookDetails.title(fields, displayName);
  }

  private void details() {
    if (markdown) {
      BookDetails.show(this, displayName, fields, null, null, null, null);
      return;
    }
    BookDetails.show(
        this,
        displayName,
        fields,
        null,
        () -> export.metadata(worker, uri, displayName, Native.EPUB_METADATA),
        this::editMetadata,
        () -> BookDetails.inspect(this, displayName, uri, Native.EPUB_METADATA, worker));
  }

  private void navigate() {
    java.util.LinkedHashMap<String, Runnable> items = new java.util.LinkedHashMap<>();
    items.put("Contents", this::contents);
    items.put("Bookmarks", () -> bookmarks(false));
    items.put("Notes & highlights", () -> bookmarks(true));
    if (!history.isEmpty()) items.put("Back to reading position", this::returnToPlace);
    toolbar.menu("Navigate", items);
  }

  private java.util.Locale speechLanguage() {
    for (int i = 0; fields != null && i < fields.length(); i++) {
      JSONArray pair = fields.optJSONArray(i);
      if (pair != null && "language".equalsIgnoreCase(pair.optString(0))) {
        java.util.Locale language =
            java.util.Locale.forLanguageTag(pair.optString(1).replace('_', '-'));
        if (!language.getLanguage().isEmpty()) return language;
      }
    }
    return java.util.Locale.getDefault();
  }

  private void readAloud() {
    if (narration.active()) {
      narration.pause();
      return;
    }
    String saved = position.getString("speechSpine", "");
    for (int i = 0; i < chapters.length(); i++) {
      if (!saved.equals(chapters.optJSONArray(i).optString(0))) continue;
      final int target = i;
      new AlertDialog.Builder(this)
          .setTitle("Read aloud")
          .setMessage("Resume the saved sentence in chapter " + (i + 1) + "?")
          .setPositiveButton(
              "Resume", (d, w) -> startSpeech(target, position.getInt("speechOffset", 0)))
          .setNeutralButton("Read from here", (d, w) -> startSpeech(chapter, page.anchor()))
          .setNegativeButton("Cancel", null)
          .show();
      return;
    }
    startSpeech(chapter, page.anchor());
  }

  private void startSpeech(int chapter, int offset) {
    narration.start(speechLanguage());
    loadNarrated(chapter, offset);
  }

  private void prepareLibraryPlace() {
    prepareLibraryPlace(chapter, page.anchor());
  }

  @Override
  public void linkedNote(int offset, String quote) {
    linkedNote(chapter, offset, quote);
  }

  private void linkedNote(int section, int offset, String quote) {
    if (loading || book == 0) return;
    prepareLibraryPlace(section, offset);
    new LibraryNote(libraryPlace, cloud, quote).choose();
  }

  private void prepareLibraryPlace(int here, int offset) {
    final int epoch = generation;
    final long handle = book;
    final JSONArray spine = chapters;
    libraryPlace =
        new LibraryPlace(
            this,
            uri,
            identity,
            worker,
            new LibraryPlace.Point() {
              public boolean active() {
                return generation == epoch && book == handle && !isDestroyed();
              }

              public JSONObject current() throws Exception {
                String text = Native.chapter(handle, here);
                return new JSONObject()
                    .put("kind", "epub")
                    .put("section", here)
                    .put("resource", LibraryPlace.resource(spine.getJSONArray(here).getString(0)))
                    .put("quote", Native.passageQuote(text, offset));
              }

              public Runnable resolve(JSONObject p) throws Exception {
                int chapter = p.getInt("section");
                if (!"epub".equals(p.getString("kind"))
                    || chapter < 0
                    || chapter >= spine.length()
                    || !LibraryPlace.resource(spine.getJSONArray(chapter).getString(0))
                        .equals(p.getString("resource")))
                  throw new IOException("Chapter identity differs.");
                int anchor =
                    Native.passageOffset(Native.chapter(handle, chapter), p.getString("quote"));
                return () -> {
                  remember();
                  load(chapter, anchor);
                };
              }
            });
  }

  private void more() {
    java.util.LinkedHashMap<String, Runnable> items = new java.util.LinkedHashMap<>();
    items.put("Open book", this::pick);
    items.put("Recent books…", () -> RecentBooks.show(this, this::open));
    items.put("Open from Nextcloud…", cloud::browse);
    items.put("Upload edited book to Nextcloud…", cloud::sync);
    if (book != 0 && !loading) {
      items.put(narration.active() ? "Pause reading aloud" : "Read aloud…", this::readAloud);
      if (markdown && "content".equals(uri.getScheme()))
        items.put(
            "Choose Markdown image folder…",
            () -> {
              imageFolderFor = identity;
              startActivityForResult(
                  new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                      .addFlags(
                          Intent.FLAG_GRANT_READ_URI_PERMISSION
                              | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),
                  MarkdownImages.PICK_FOLDER);
            });
      items.put("Book details", this::details);
      items.put("Extract content", this::extractContent);
      items.put("Page actions", this::pageActions);
      items.put("Hide controls", this::toggleControls);
    }
    items.put("Reading options", window::options);
    items.put("Keyboard controls", window::help);
    if (book != 0 && !loading && !markdown) {
      bookActions.libraryMenu(
          items,
          this,
          identity,
          () -> {
            prepareLibraryPlace();
            return libraryPlace;
          },
          cloud);
    }
    toolbar.showMore(items);
  }

  @Override
  protected void onDestroy() {
    narration.pause();
    export.cancelRange();
    ++generation;
    ++figureRequest;
    if (marks != null) marks.close();
    final long old = book;
    worker.execute(() -> release(old));
    worker.shutdown();
    if (cloud != null) cloud.close();
    super.onDestroy();
  }
}
