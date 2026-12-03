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
  private final int margin;
  private ChapterText chapter;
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
  private final Paint marker = new Paint();
  private final android.graphics.Path selection = new android.graphics.Path();
  private int matchStart, matchEnd = -1;
  private float downX;
  private float downY;

  interface Listener {
    void turn(boolean forward);

    void pageChanged(int number, int total);

    void illustrationChanged(int index);

    void toggleControls();

    void reportFullyDrawn();

    void follow(ChapterText.Link link);
  }

  private final Listener listener;

  ReadingPage(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    margin = Math.round(18 * getResources().getDisplayMetrics().density);
    paint.setColor(0xff171717);
    paint.setTypeface(Typeface.SERIF);
    setBackgroundColor(0xfffaf9f4);
    setClickable(true);
  }

  void contrast(boolean high) {
    setBackgroundColor(high ? 0xffffffff : 0xfffaf9f4);
    marker.setColor(high ? 0xffc7c7c7 : 0xffffdc7d);
    paint.setColor(high ? 0xff000000 : 0xff171717);
    invalidate();
  }

  void font(int sp) {
    float size = sp * getResources().getDisplayMetrics().scaledDensity;
    if (size == paint.getTextSize()) return;
    paint.setTextSize(size);
    reflow();
  }

  void show(ChapterText chapter, int offset, int figure, int direction, int sp) {
    paint.setTextSize(sp * getResources().getDisplayMetrics().scaledDensity);
    loaded = true;
    this.chapter = chapter;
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
    activeFigure =
        figure >= firstFigure && figure - firstFigure < offsets.length ? figure - firstFigure : -1;
    landing = direction;
    requested = Integer.MIN_VALUE;
    image = null;
    imageError = null;
    matchEnd = -1;
    anchor = Math.max(0, Math.min(end, offset) - start);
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
    matchStart = Math.max(0, start);
    matchEnd = Math.min(end, text.length());
    invalidate();
  }

  int anchor() {
    return chapter == null ? 0 : chapter.blocks[block] + anchor;
  }

  boolean step(boolean forward) {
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

  int figure() {
    return activeFigure < 0 ? -1 : activeFigure + firstFigure;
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
    layout =
        StaticLayout.Builder.obtain(text, 0, text.length(), paint, width)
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
    items = Native.pageItems(starts, offsets, text.length(), only);
    page = textPage(anchor);
    int target = activeFigure >= 0 && activeFigure < offsets.length ? activeFigure : ~page;
    slot = 0;
    for (int i = 0; i < items.length; i++)
      if (items[i] == target) {
        slot = i;
        break;
      }
    if (landing != 0 || only) {
      if (landing != 0) slot = landing > 0 ? 0 : items.length - 1;
      select(slot);
    } else {
      // Hold the original passage offset when a resize moves its page start.
      activeFigure = items[slot] >= 0 ? items[slot] : -1;
    }
    landing = 0;
    update();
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
      listener.illustrationChanged(figure());
    }
    int end = page + 1 < starts.length ? starts[page + 1] : text.length();
    setContentDescription(
        activeFigure >= 0
            ? (image == null ? imageError : chapter.captions[figure()])
            : text.subSequence(starts[page], end).toString());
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
    if (matchEnd > matchStart
        && matchEnd > starts[page]
        && (page + 1 == starts.length || matchStart < starts[page + 1])) {
      selection.reset();
      layout.getSelectionPath(matchStart, matchEnd, selection);
      canvas.drawPath(selection, marker);
    }
    layout.draw(canvas);
    canvas.restore();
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
  public boolean onTouchEvent(MotionEvent event) {
    if (event.getAction() == MotionEvent.ACTION_DOWN) {
      downX = event.getX();
      downY = event.getY();
      return true;
    }
    if (event.getAction() == MotionEvent.ACTION_UP) {
      if (Math.abs(event.getY() - downY) < margin * 2) {
        performClick();
        float dx = event.getX() - downX;
        float x = event.getX() / Math.max(1, getWidth());
        if (Math.abs(dx) <= margin && followAt(event.getX(), event.getY())) return true;
        if (Math.abs(dx) <= margin && x >= 0.4f && x <= 0.6f) listener.toggleControls();
        else listener.turn(Math.abs(dx) > margin ? dx < 0 : x >= 0.5f);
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
