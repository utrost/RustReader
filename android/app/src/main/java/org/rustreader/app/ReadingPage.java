package org.rustreader.app;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.text.Layout;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.view.MotionEvent;
import android.view.View;
import java.util.Arrays;

final class ReadingPage extends View {
  private final TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG);
  private int margin;
  private float spacing = 1;
  private final int swipeThreshold;
  private ChapterText chapter;
  private InlineFigures flow;
  private boolean publisher = true;
  private int paper = 0xfffaf9f4, ink = 0xff171717;
  private int block, firstFigure;
  private android.text.Spanned text = new android.text.SpannableString("");
  private StaticLayout layout;
  private int[] starts = {0}, headings = {};
  private int anchor;
  private int page, slot, activeFigure = -1;
  private int[] items = {-1}, offsets = {};
  private boolean only, loaded, reported;
  private int landing;
  private int requested = Integer.MIN_VALUE;
  private Bitmap image;
  private String imageError;
  private final Paint imagePaint = new Paint(Paint.FILTER_BITMAP_FLAG);
  private final RectF imageBox = new RectF();
  private final Paint paperPaint = new Paint();
  private final Paint marker = new Paint();
  private final Paint highlighter = new Paint();
  private final PassageSelection selected;
  private final AccessiblePage accessible;
  private final java.util.ArrayList<int[]> highlighted = new java.util.ArrayList<>();
  private final android.graphics.Path selection = new android.graphics.Path();
  private int matchStart, matchEnd = -1;
  private float downX;
  private float downY;

  interface Listener {
    void turn(boolean forward);

    void pageChanged(int number, int total);

    void illustrationChanged(int index);

    void inlineIllustration(int index);

    void toggleControls();

    void reportFullyDrawn();

    void follow(ChapterText.Link link);

    void copy(int start, int end, String quote);

    default void findSelection(String text) {}

    default String extendAction() {
      return null;
    }

    default void extend(int start, int end) {}

    void linkedNote(int offset, String quote);

    void annotate(int offset, String quote, boolean note);
  }

  private final Listener listener;

  ReadingPage(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    selected = new PassageSelection(this);
    accessible = new AccessiblePage(this);
    margin = Math.round(18 * getResources().getDisplayMetrics().density);
    swipeThreshold = margin;
    paint.setColor(0xff171717);
    paint.setTypeface(Typeface.SERIF);
    setBackgroundColor(0xfffaf9f4);
    setClickable(true);
  }

  void applyStyle(ReadingStyle style) {
    publisher = style.theme() == ReadingStyle.LIGHT;
    paper = style.paper();
    ink = style.ink();
    applyColors();
    marker.setColor(
        style.theme() == ReadingStyle.DARK
            ? 0xff695014
            : style.theme() == ReadingStyle.CONTRAST ? 0xffc7c7c7 : 0xffffdc7d);

    highlighter.setColor(
        style.theme() == ReadingStyle.DARK
            ? 0xff495325
            : style.theme() == ReadingStyle.CONTRAST ? 0xffcccccc : 0xffdce89d);
    int inset = Math.round(style.marginDp() * getResources().getDisplayMetrics().density);
    float size = style.size() * getResources().getDisplayMetrics().scaledDensity;
    Typeface face = style.sans() ? Typeface.SANS_SERIF : Typeface.SERIF;
    if (size != paint.getTextSize()
        || face != paint.getTypeface()
        || spacing != style.lineSpacing()
        || margin != inset) {
      paint.setTextSize(size);
      paint.setTypeface(face);
      margin = inset;
      spacing = style.lineSpacing();
      reflow();
    }
    invalidate();
  }

  private void applyColors() {
    if (chapter != null) chapter.publisher = publisher;
    setBackgroundColor(
        publisher && chapter != null && chapter.paper != null ? chapter.paper : paper);
    paint.setColor(publisher && chapter != null && chapter.ink != null ? chapter.ink : ink);
  }

  void show(ChapterText chapter, int offset, int figure, int direction, int sp) {
    paint.setTextSize(sp * getResources().getDisplayMetrics().scaledDensity);
    loaded = true;
    selected.end();
    highlighted.clear();
    this.chapter = chapter;
    applyColors();
    only = chapter.imageOnly;
    int location =
        figure >= 0 && figure < chapter.offsets.length ? chapter.offsets[figure] : offset;
    int index = Arrays.binarySearch(chapter.blocks, Math.max(0, location));
    showBlock(index >= 0 ? index : -index - 2, offset, figure, direction);
  }

  private void showBlock(int index, int offset, int figure, int direction) {
    block = index;
    int start = chapter.blocks[index];
    boolean last = index + 1 == chapter.blocks.length;
    int end = last ? chapter.text.length() : chapter.blocks[index + 1];
    if (chapter.blocks.length == 1) {
      text = chapter.text;
      headings = chapter.headings;
      offsets = chapter.offsets;
      firstFigure = 0;
    } else {
      text = (android.text.Spanned) chapter.text.subSequence(start, end);
      firstFigure = lowerBound(chapter.offsets, start);
      int after = last ? chapter.offsets.length : lowerBound(chapter.offsets, end);
      offsets = Arrays.copyOfRange(chapter.offsets, firstFigure, after);
      for (int i = 0; i < offsets.length; i++) offsets[i] -= start;
      int first = lowerBound(chapter.headings, start) & ~1;
      int stop = Math.min(chapter.headings.length, (lowerBound(chapter.headings, end) + 1) & ~1);
      headings = Arrays.copyOfRange(chapter.headings, first, stop);
      for (int i = 0; i < headings.length; i++)
        headings[i] = Math.max(0, Math.min(end - start, headings[i] - start));
    }
    flow = new InlineFigures(only ? new int[0] : offsets, firstFigure, chapter.captions);
    text = flow.layout(text);
    headings = headings.clone();
    for (int i = 0; i < headings.length; i++)
      headings[i] = i % 2 == 0 ? flow.after(headings[i]) : flow.before(headings[i]);
    activeFigure =
        only && figure >= firstFigure && figure - firstFigure < offsets.length
            ? figure - firstFigure
            : -1;
    landing = direction;
    requested = Integer.MIN_VALUE;
    image = null;
    imageError = null;
    matchEnd = -1;
    anchor = flow.after(Math.max(0, Math.min(end, offset) - start));
    if (!only && figure >= firstFigure && figure < firstFigure + offsets.length)
      anchor = flow.marker(figure);
    reflow();
  }

  private static int lowerBound(int[] values, int key) {
    int lo = 0, hi = values.length;
    while (lo < hi) {
      int mid = (lo + hi) >>> 1;
      if (values[mid] < key) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  void highlight(int start, int end) {
    int base = chapter.blocks[block];
    start -= base;
    end = end < 0 ? -1 : end - base;
    matchStart = flow.after(Math.max(0, start));
    matchEnd = end < 0 ? -1 : flow.before(Math.max(0, end));
    invalidate();
  }

  String reference(String title, int offset, int figure) {
    if (figure >= 0) return title + " · Illustration " + (figure + 1);
    return title + " · Paragraph " + paragraph(offset);
  }

  int paragraph(int offset) {
    int paragraph = 1, end = Math.min(offset, chapter.text.length());
    for (int i = 1; i < end; i++)
      if (chapter.text.charAt(i - 1) == '\n' && chapter.text.charAt(i) == '\n') {
        paragraph++;
        i++;
      }
    return paragraph;
  }

  String bookmarkLabel(String chapterName) {
    if (activeFigure >= 0) return chapterName + " · Illustration " + (figure() + 1);
    int start = anchor(), end = Math.min(chapter.text.length(), start + 55);
    if (end < chapter.text.length() && Character.isLowSurrogate(chapter.text.charAt(end))) end--;
    String excerpt = chapter.text.subSequence(start, end).toString().trim();
    int newline = excerpt.indexOf('\n');
    if (newline >= 0) excerpt = excerpt.substring(0, newline);
    return excerpt.isEmpty() ? chapterName : excerpt;
  }

  void highlights(java.util.List<Bookmarks.Entry> entries, String spine) {
    highlighted.clear();
    if (chapter != null)
      for (Bookmarks.Entry entry : entries) {
        org.json.JSONArray parts = entry.place.optJSONArray(4);
        if (parts != null) {
          for (int i = 0; i < parts.length(); i++) {
            org.json.JSONObject part = parts.optJSONObject(i);
            if (part == null || !spine.equals(part.optString("spine"))) continue;
            org.json.JSONObject span = part.optJSONObject("quote");
            if (span == null) continue;
            int a = span.optInt("start", -1), b = span.optInt("end", -1);
            if (a >= 0 && b > a && b <= entry.quote.length()) {
              addHighlight(part.optInt("offset", -1), entry.quote.substring(a, b));
            }
          }
        } else if (entry.place.optString(0).equals(spine) && !entry.quote.isEmpty()) {
          addHighlight(entry.place.optInt(1, -1), entry.quote);
        }
      }
    invalidate();
  }

  private void addHighlight(int start, String quote) {
    if (start >= 0
        && start <= chapter.text.length() - quote.length()
        && android.text.TextUtils.indexOf(chapter.text, quote, start, start + quote.length())
            == start) {
      highlighted.add(new int[] {start, start + quote.length()});
    }
  }

  int visibleStart() {
    return starts[page];
  }

  private int visibleEnd() {
    return page + 1 == starts.length ? text.length() : starts[page + 1];
  }

  @Override
  public android.view.accessibility.AccessibilityNodeProvider getAccessibilityNodeProvider() {
    return accessible != null && accessible.active()
        ? accessible
        : super.getAccessibilityNodeProvider();
  }

  @Override
  public boolean dispatchHoverEvent(MotionEvent event) {
    return accessible.hover(event) || super.dispatchHoverEvent(event);
  }

  void accessibleParts(java.util.List<AccessiblePage.Part> parts) {
    if (chapter == null || layout == null || activeFigure >= 0) return;
    int end = visibleEnd();
    for (int at = visibleStart(); at < end; ) {
      int stop = text.nextSpanTransition(at, end, ChapterText.Link.class);
      int newline = android.text.TextUtils.indexOf(text, '\n', at, stop);
      if (newline >= 0) stop = newline == at ? at + 1 : newline;
      final int start = at;
      at = stop;
      String label = selectedText(start, stop).trim();
      int figure = flow.figureAt(start);
      if (label.isEmpty() && figure >= 0 && text.charAt(start) == '\ufffc')
        label = chapter.captions[figure];
      if (label.isEmpty()) continue;
      int h = Arrays.binarySearch(headings, start);
      boolean heading = h >= 0 ? h % 2 == 0 : (-h - 1) % 2 != 0;
      ChapterText.Link[] links = text.getSpans(start, stop, ChapterText.Link.class);
      Runnable follow =
          links.length == 0
              ? null
              : () -> {
                anchor = start;
                listener.follow(links[0]);
              };
      android.graphics.Path shape = new android.graphics.Path();
      layout.getSelectionPath(start, stop, shape);
      RectF bounds = new RectF();
      shape.computeBounds(bounds, true);
      bounds.offset(margin, margin - layout.getLineTop(layout.getLineForOffset(visibleStart())));
      android.graphics.Rect rect = new android.graphics.Rect();
      bounds.roundOut(rect);
      if (rect.intersect(0, 0, getWidth(), getHeight()))
        parts.add(new AccessiblePage.Part(stop, label, rect, heading, follow));
    }
  }

  void actions(android.app.Activity activity) {
    if (chapter == null || flow == null || layout == null) return;
    PageActions actions = new PageActions(activity);
    int start = visibleStart(), end = visibleEnd();
    int base = chapter.blocks[block] + flow.source(start);
    if (activeFigure < 0) {
      actions.text(
          selectedText(start, end),
          listener.extendAction(),
          (choice, a, b, quote) -> {
            if (choice == PageActions.Action.COPY) listener.copy(base + a, base + b, quote);
            else if (choice == PageActions.Action.LINKED_NOTE) listener.linkedNote(base + a, quote);
            else if (choice == PageActions.Action.FIND) listener.findSelection(quote);
            else if (choice == PageActions.Action.EXTEND) listener.extend(base + a, base + b);
            else listener.annotate(base + a, quote, choice == PageActions.Action.NOTE);
          });
      for (ChapterText.Link link : text.getSpans(start, end, ChapterText.Link.class)) {
        int a = Math.max(start, text.getSpanStart(link)), b = Math.min(end, text.getSpanEnd(link));
        if (a < b) actions.add("Follow link · " + selectedText(a, b), () -> listener.follow(link));
      }
      flow.actions(activity, start, end, actions);
    }
    actions.show("Page actions");
  }

  String visibleText() {
    return text.subSequence(visibleStart(), visibleEnd()).toString();
  }

  String selectedText(int start, int end) {
    int base = chapter.blocks[block];
    return chapter.text.subSequence(base + flow.source(start), base + flow.source(end)).toString();
  }

  void findSelection(String quote) {
    listener.findSelection(quote);
  }

  String extendAction() {
    return listener.extendAction();
  }

  void extend(int start, int end) {
    int base = chapter.blocks[block];
    listener.extend(base + flow.source(start), base + flow.source(end));
  }

  void copy(int start, int end, String quote) {
    int base = chapter.blocks[block];
    listener.copy(base + flow.source(start), base + flow.source(end), quote);
  }

  int readerPageInChapter() {
    return block == 0 ? page + 1 : 0;
  }

  void linkedNote(int start, String quote) {
    listener.linkedNote(chapter.blocks[block] + flow.source(start), quote);
  }

  void annotate(int start, String quote, boolean note) {
    listener.annotate(chapter.blocks[block] + flow.source(start), quote, note);
  }

  int selectableOffset(float x, float y, boolean clamp) {
    if (layout == null || activeFigure >= 0) return -1;
    int top = layout.getLineTop(layout.getLineForOffset(visibleStart()));
    float local = y - margin + top;
    int line = layout.getLineForVertical((int) local);
    float horizontal = x - margin;
    if (!clamp
        && (y < margin
            || y > getHeight() - margin
            || local >= layout.getHeight()
            || horizontal < layout.getLineLeft(line)
            || horizontal > layout.getLineRight(line))) return -1;
    int offset = layout.getOffsetForHorizontal(line, horizontal);
    if (!clamp && (flow.figureAt(offset) >= 0 || offset < visibleStart() || offset > visibleEnd()))
      return -1;
    return Math.max(visibleStart(), Math.min(visibleEnd(), offset));
  }

  android.graphics.Rect cursorRect(int offset) {
    int line = layout.getLineForOffset(offset);
    int top = margin - layout.getLineTop(layout.getLineForOffset(visibleStart()));
    int x = margin + Math.round(layout.getPrimaryHorizontal(offset));
    return new android.graphics.Rect(
        x, top + layout.getLineTop(line), x + 1, top + layout.getLineBottom(line));
  }

  void focusPassage() {
    accessible.focusPassage(anchor);
  }

  void revealSentence(int source) {
    int index = Arrays.binarySearch(chapter.blocks, source);
    int target = index >= 0 ? index : -index - 2;
    if (target != block) {
      showBlock(target, source, -1, 0);
      return;
    }
    int offset = flow.after(source - chapter.blocks[block]);
    if (offset < visibleStart() || offset >= visibleEnd()) {
      int next = textPage(offset);
      for (int i = 0; i < items.length; i++) {
        if (items[i] == ~next) {
          select(i);
          update();
          break;
        }
      }
    }
    anchor = offset;
    refreshStatus();
  }

  int anchor() {
    return chapter == null ? 0 : chapter.blocks[block] + flow.source(anchor);
  }

  boolean step(boolean forward) {
    selected.end();
    int next = slot + (forward ? 1 : -1);
    if (next < 0 || next >= items.length) {
      int adjacent = block + (forward ? 1 : -1);
      if (chapter == null || adjacent < 0 || adjacent >= chapter.blocks.length) return false;
      showBlock(
          adjacent, forward ? chapter.blocks[adjacent] : Integer.MAX_VALUE, -1, forward ? 1 : -1);
      return true;
    }
    select(next);
    update();
    return true;
  }

  String[] captions() {
    return chapter.captions;
  }

  int figure() {
    return activeFigure < 0
        ? (flow == null ? -1 : flow.figureAt(anchor))
        : activeFigure + firstFigure;
  }

  private void select(int next) {
    slot = next;
    int item = items[slot];
    activeFigure = item >= 0 ? item : -1;
    if (item >= 0) {
      anchor = offsets[item];
      page = textPage(anchor);
    } else {
      page = ~item;
      anchor = starts[page];
    }
  }

  private int textPage(int offset) {
    int index = Arrays.binarySearch(starts, offset);
    return index >= 0 ? index : Math.max(0, -index - 2);
  }

  void inlineResult(int index, Bitmap value) {
    if (flow != null) flow.result(index, value);
    invalidate();
  }

  void imageResult(Bitmap value, String error) {
    image = value;
    imageError = error;
    setContentDescription(error == null ? chapter.captions[figure()] : error);
    invalidate();
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    reflow();
  }

  private void reflow() {
    if (!loaded) return;
    int width = getWidth() - 2 * margin, height = getHeight() - 2 * margin;
    if (width <= 0 || height <= 0) return;
    flow.size(width, height);
    layout =
        StaticLayout.Builder.obtain(text, 0, text.length(), paint, width)
            .setLineSpacing(0, spacing)
            .setIncludePad(false)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .build();
    int lines = layout.getLineCount();
    int[] ends = new int[lines], bottoms = new int[lines];
    for (int i = 0; i < lines; i++) {
      ends[i] = layout.getLineEnd(i);
      bottoms[i] = layout.getLineBottom(i);
    }
    starts = Native.pages(ends, bottoms, height, headings);
    if (chapter.blocks.length > 1) {
      int end = text.length();
      while (end > 0 && text.charAt(end - 1) == '\n') end--;
      int count = Math.max(1, lowerBound(starts, end));
      if (count < starts.length) starts = Arrays.copyOf(starts, count);
    }
    if (only) items = Native.pageItems(starts, offsets, text.length(), true);
    else {
      items = new int[starts.length];
      for (int i = 0; i < items.length; i++) items[i] = ~i;
    }
    page = textPage(anchor);
    int target = activeFigure >= 0 && activeFigure < offsets.length ? activeFigure : ~page;
    slot = 0;
    for (int i = 0; i < items.length; i++)
      if (items[i] == target) {
        slot = i;
        break;
      }
    if (landing != 0 || (only && activeFigure < 0)) {
      if (landing != 0) slot = landing > 0 ? 0 : items.length - 1;
      select(slot);
    } else {
      // Hold the original passage offset when a resize moves its page start.
      activeFigure = items[slot] >= 0 ? items[slot] : -1;
    }
    landing = 0;
    update();
  }

  void endOfBook() {
    anchor = flow.after(chapter.text.length() - chapter.blocks[block]);
    refreshStatus();
  }

  double chapterFraction() {
    return chapter == null ? 0 : (double) anchor() / Math.max(1, chapter.text.length());
  }

  void refreshStatus() {
    listener.pageChanged(slot + 1, items.length);
  }

  int chapterPercent() {
    return chapter == null || chapter.blocks.length == 1
        ? -1
        : (int) (100L * anchor() / chapter.text.length());
  }

  private void update() {
    listener.pageChanged(slot + 1, items.length);
    if (requested != activeFigure) {
      requested = activeFigure;
      image = null;
      imageError = null;
      listener.illustrationChanged(activeFigure < 0 ? -1 : figure());
    }
    int end = page + 1 < starts.length ? starts[page + 1] : text.length();
    if (!only) flow.visible(starts[page], end, listener);
    setContentDescription(
        activeFigure >= 0
            ? (image == null ? imageError : chapter.captions[figure()])
            : selectedText(starts[page], end));
    accessible.changed();
    invalidate();
  }

  @Override
  protected void onDraw(Canvas canvas) {
    if (layout == null) return;
    if (loaded && !reported && (activeFigure < 0 || image != null || imageError != null)) {
      reported = true;
      post(listener::reportFullyDrawn);
    }
    if (activeFigure >= 0) {
      if (image != null) {
        float w = getWidth() - 2f * margin, h = getHeight() - 2f * margin - paint.getTextSize() * 2;
        float scale = Math.min(w / image.getWidth(), h / image.getHeight());
        if (scale <= 0) return;
        float iw = image.getWidth() * scale, ih = image.getHeight() * scale;
        float left = margin + (w - iw) / 2, top = margin + (h - ih) / 2;
        imageBox.set(left, top, left + iw, top + ih);
        canvas.drawBitmap(image, null, imageBox, imagePaint);
        canvas.drawText(
            android.text.TextUtils.ellipsize(
                    chapter.captions[figure()], paint, w, android.text.TextUtils.TruncateAt.END)
                .toString(),
            margin,
            getHeight() - margin,
            paint);
      } else {
        canvas.drawText(
            imageError == null ? "Opening illustration…" : imageError,
            margin,
            margin + paint.getTextSize(),
            paint);
      }
      return;
    }
    int top = layout.getLineTop(layout.getLineForOffset(starts[page]));
    int bottom =
        page + 1 == starts.length
            ? layout.getHeight()
            : layout.getLineTop(layout.getLineForOffset(starts[page + 1]));
    canvas.save();
    canvas.translate(margin, margin);
    canvas.clipRect(0, 0, layout.getWidth(), Math.min(getHeight() - 2 * margin, bottom - top));
    canvas.translate(0, -top);
    if (publisher) drawBackgrounds(canvas);
    if (matchEnd > matchStart
        && matchEnd > starts[page]
        && (page + 1 == starts.length || matchStart < starts[page + 1])) {
      selection.reset();
      layout.getSelectionPath(matchStart, matchEnd, selection);
      canvas.drawPath(selection, marker);
    }
    int base = chapter.blocks[block];
    for (int[] range : highlighted) {
      int a = Math.max(visibleStart(), flow.after(Math.max(0, range[0] - base))),
          b = Math.min(visibleEnd(), flow.before(range[1] - base));
      if (a < b) {
        selection.reset();
        layout.getSelectionPath(a, b, selection);
        canvas.drawPath(selection, highlighter);
      }
    }
    selected.draw(canvas, layout);
    layout.draw(canvas);
    canvas.restore();
  }

  private void drawBackgrounds(Canvas canvas) {
    int from = visibleStart(), to = visibleEnd();
    ChapterText.Colors[] colors = text.getSpans(from, to, ChapterText.Colors.class);
    for (int pass = 0; pass < 2; pass++)
      for (ChapterText.Colors span : colors) {
        Integer color = pass == 0 ? span.block : span.bg;
        if (color == null) continue;
        int a = Math.max(from, text.getSpanStart(span)), b = Math.min(to, text.getSpanEnd(span));
        if (a >= b) continue;
        paperPaint.setColor(color);
        if (pass == 0) {
          canvas.drawRect(
              0,
              layout.getLineTop(layout.getLineForOffset(a)),
              layout.getWidth(),
              layout.getLineBottom(layout.getLineForOffset(b - 1)),
              paperPaint);
        } else {
          selection.reset();
          layout.getSelectionPath(a, b, selection);
          canvas.drawPath(selection, paperPaint);
        }
      }
  }

  private boolean followAt(float x, float y) {
    if (activeFigure >= 0 || layout == null) return false;
    float horizontal = x - margin;
    int firstLine = layout.getLineForOffset(starts[page]);
    float vertical = y - margin + layout.getLineTop(firstLine);
    if (y < margin || y > getHeight() - margin || vertical >= layout.getHeight()) return false;
    int line = layout.getLineForVertical((int) vertical);
    if (horizontal < layout.getLineLeft(line) || horizontal > layout.getLineRight(line))
      return false;
    int offset = layout.getOffsetForHorizontal(line, horizontal);
    int end = page + 1 == starts.length ? text.length() : starts[page + 1];
    if (offset < starts[page] || offset > end) return false;
    if (flow.enlarge(getContext(), offset)) return true;
    for (ChapterText.Link link : text.getSpans(offset, offset, ChapterText.Link.class)) {
      int a = Math.max(layout.getLineStart(line), text.getSpanStart(link));
      int b = Math.min(layout.getLineEnd(line), text.getSpanEnd(link));
      if (a >= b) continue;
      float left = layout.getPrimaryHorizontal(a);
      float right =
          b == layout.getLineEnd(line) ? layout.getLineRight(line) : layout.getPrimaryHorizontal(b);
      if (horizontal < Math.min(left, right) || horizontal > Math.max(left, right)) continue;
      listener.follow(link);
      return true;
    }
    return false;
  }

  @Override
  public boolean onGenericMotionEvent(MotionEvent event) {
    float delta = event.getAxisValue(MotionEvent.AXIS_VSCROLL);
    if (loaded
        && event.getActionMasked() == MotionEvent.ACTION_SCROLL
        && android.view.KeyEvent.metaStateHasNoModifiers(event.getMetaState())
        && Math.abs(delta) > Math.abs(event.getAxisValue(MotionEvent.AXIS_HSCROLL))) {
      listener.turn(delta < 0);
      return true;
    }
    return super.onGenericMotionEvent(event);
  }

  @Override
  public boolean onTouchEvent(MotionEvent event) {
    if (selected.touch(event)) return true;
    if (event.getAction() == MotionEvent.ACTION_DOWN) {
      downX = event.getX();
      downY = event.getY();
      return true;
    }
    if (event.getAction() == MotionEvent.ACTION_UP) {
      if (Math.abs(event.getY() - downY) < swipeThreshold * 2) {
        performClick();
        float dx = event.getX() - downX;
        float x = event.getX() / Math.max(1, getWidth());
        if (Math.abs(dx) <= swipeThreshold && followAt(event.getX(), event.getY())) return true;
        if (Math.abs(dx) <= swipeThreshold && x >= 0.4f && x <= 0.6f) listener.toggleControls();
        else listener.turn(Math.abs(dx) > swipeThreshold ? dx < 0 : x >= 0.5f);
      }
      return true;
    }
    return super.onTouchEvent(event);
  }

  @Override
  public boolean performClick() {
    super.performClick();
    return true;
  }
}
