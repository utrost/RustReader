package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.*;

final class SpreadView extends View {
  private final Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
  private final RectF rect = new RectF(), box = new RectF();
  private final Paint marker = new Paint();
  private final Paint selectionOutline = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final RectF selectionPage = new RectF();
  private final Paint annotation = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final android.util.SparseArray<java.util.List<float[]>> highlights =
      new android.util.SparseArray<>();
  private boolean selecting, rtl;
  private int selectedPage = -1;
  private boolean regionMode;
  private float[] selectionStart;
  private float dragX, dragY, downX, downY;
  private float[] boxes = {}, facingBoxes = {};
  private int first, markedPage = -1;
  private boolean reveal;
  private final Paint unavailable = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final ScaleGestureDetector pinch;
  private final GestureDetector gestures;
  private FixedDocument.PageImage[] pages = {};
  private float zoom = 1, scrollX, scrollY, width, height;
  private boolean pinching, dragging, fitPage, reported;
  private float touchZoom;
  private long pendingTapUp = -1;
  private float tapX, tapY;
  private boolean secondTap;
  private final int doubleTapSlop;
  private final Runnable confirmTap = this::confirmTap;

  interface Listener {
    void turn(boolean forward);

    void moved();

    void viewportChanged();

    void pageTap(int page, float[] point, Runnable miss);

    void selectText(int page, float[] from, int last, float[] to);

    void selectRegion(int page, float[] bounds);

    void toggleControls();

    void reportFullyDrawn();
  }

  private final Listener listener;

  SpreadView(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    doubleTapSlop = ViewConfiguration.get(context).getScaledDoubleTapSlop();
    unavailable.setTextSize(15 * getResources().getDisplayMetrics().scaledDensity);
    unavailable.setTextAlign(Paint.Align.CENTER);
    marker.setColor(0x70ffc11f);
    selectionOutline.setStyle(Paint.Style.STROKE);
    selectionOutline.setStrokeWidth(2 * getResources().getDisplayMetrics().density);
    selectionOutline.setColor(0xff174f72);
    annotation.setColor(0x66aed13b);
    setBackgroundColor(0xffdeded8);
    pinch =
        new ScaleGestureDetector(
            context,
            new ScaleGestureDetector.SimpleOnScaleGestureListener() {
              @Override
              public boolean onScale(ScaleGestureDetector d) {
                zoomAt(zoom * d.getScaleFactor(), d.getFocusX(), d.getFocusY());
                return true;
              }
            });
    pinch.setQuickScaleEnabled(false);
    gestures =
        new GestureDetector(
            context,
            new GestureDetector.SimpleOnGestureListener() {
              @Override
              public boolean onDown(MotionEvent e) {
                secondTap = false;
                if (pendingTapUp >= 0) {
                  long gap = e.getEventTime() - pendingTapUp;
                  float dx = e.getX() - tapX, dy = e.getY() - tapY;
                  secondTap =
                      gap >= 0
                          && gap <= ViewConfiguration.getDoubleTapTimeout()
                          && dx * dx + dy * dy <= doubleTapSlop * doubleTapSlop;
                  removeCallbacks(confirmTap);
                  if (secondTap) {
                    pendingTapUp = -1;
                    zoomAt(zoom == 1 ? 2 : 1, tapX, tapY);
                    listener.moved();
                    listener.viewportChanged();
                  } else {
                    confirmTap();
                  }
                }
                return true;
              }

              @Override
              public boolean onScroll(MotionEvent a, MotionEvent b, float dx, float dy) {
                dragging = true;
                if (!pinching) {
                  scrollX += dx;
                  scrollY += dy;
                  clamp();
                  invalidate();
                }
                return true;
              }

              @Override
              public boolean onFling(MotionEvent a, MotionEvent b, float vx, float vy) {
                if (a == null || pinching || width * scale() > getWidth() + 1) return false;
                float dx = b.getX() - a.getX();
                if (Math.abs(dx) < getWidth() * 0.12f
                    || Math.abs(dx) < 2 * Math.abs(b.getY() - a.getY())) return false;
                listener.turn((dx < 0) != rtl);
                return true;
              }

              @Override
              public boolean onSingleTapUp(MotionEvent e) {
                if (secondTap || pinching) return true;
                tapX = e.getX();
                tapY = e.getY();
                pendingTapUp = e.getEventTime();
                long timeout = ViewConfiguration.getDoubleTapTimeout();
                // Queued hardware samples can be delivered in different frames.
                // Give a late second DOWN time to arrive, then compare event times.
                long lag = android.os.SystemClock.uptimeMillis() - pendingTapUp;
                postDelayed(confirmTap, timeout + Math.min(2 * timeout, 2 * Math.max(0, lag)));
                return true;
              }
            });
    // This surface has no long-press action. On a busy reader the framework
    // can otherwise expire its long-press timer as soon as an old DOWN is
    // delivered, swallowing a real double tap before its queued UP arrives.
    gestures.setIsLongpressEnabled(false);
    gestures.setOnDoubleTapListener(null);
  }

  private void confirmTap() {
    if (pendingTapUp < 0) return;
    pendingTapUp = -1;
    float x = tapX / Math.max(1, getWidth());
    Runnable miss =
        () -> {
          if (x >= 0.4f && x <= 0.6f) listener.toggleControls();
          else listener.turn((x >= 0.5f) != rtl);
        };
    float[] location = point(-1, tapX, tapY);
    if (location == null) miss.run();
    else listener.pageTap(selectedPage, location, miss);
  }

  @Override
  protected void onDetachedFromWindow() {
    removeCallbacks(confirmTap);
    pendingTapUp = -1;
    super.onDetachedFromWindow();
  }

  private void zoomAt(float value, float fx, float fy) {
    float before = scale(), oldLeft = left(), oldTop = top();
    zoom = Math.max(1, Math.min(4, value));
    float after = scale();
    scrollX = (fx - oldLeft) * after / before - fx + centered(width * after, getWidth());
    scrollY = (fy - oldTop) * after / before - fy + centered(height * after, getHeight());
    clamp();
    invalidate();
  }

  float zoom() {
    return zoom;
  }

  boolean fitsPage() {
    return fitPage;
  }

  float x() {
    return scrollX / Math.max(1, getWidth());
  }

  float y() {
    return scrollY / Math.max(1, getWidth());
  }

  void direction(boolean rtl) {
    this.rtl = rtl;
  }

  private int indexAt(int slot) {
    return rtl ? pages.length - 1 - slot : slot;
  }

  Bitmap visiblePage(int page) {
    int index = page - first;
    return index >= 0 && index < pages.length ? pages[index].bitmap : null;
  }

  void show(
      int start, FixedDocument.PageImage[] images, float level, float x, float y, boolean fit) {
    first = start;
    pages = images;
    width = height = 0;
    for (FixedDocument.PageImage image : pages) {
      width += image.width;
      height = Math.max(height, image.height);
    }
    fitPage = fit;
    zoom = level;
    scrollX = x * getWidth();
    scrollY = y * getWidth();
    clamp();
    revealMatch();
    invalidate();
  }

  void highlights(java.util.List<Bookmarks.Entry> entries) {
    highlights.clear();
    for (Bookmarks.Entry entry : entries) {
      int page = entry.place.optInt(0);
      addHighlight(page, entry.place.optJSONArray(1));
      addHighlight(page + 1, entry.place.optJSONArray(2));
    }
    invalidate();
  }

  private void addHighlight(int page, org.json.JSONArray bounds) {
    if (bounds == null) return;
    java.util.List<float[]> values = highlights.get(page);
    if (values == null) {
      values = new java.util.ArrayList<>();
      highlights.put(page, values);
    }
    values.add(rectangles(bounds));
  }

  static float[] rectangles(org.json.JSONArray bounds) {
    float[] values = new float[bounds.length() * 4];
    for (int i = 0; i < bounds.length(); i++) {
      org.json.JSONArray rect = bounds.optJSONArray(i);
      if (rect != null)
        for (int j = 0; j < 4; j++) values[i * 4 + j] = (float) rect.optDouble(j, 0);
    }
    return values;
  }

  void selectText(boolean enable) {
    selecting = enable;
    regionMode = false;
    selectionStart = null;
    selectedPage = -1;
    pendingTapUp = -1;
    removeCallbacks(confirmTap);
    invalidate();
  }

  boolean isSelecting() {
    return selecting;
  }

  void drawRegion() {
    selectText(true);
    regionMode = true;
  }

  private float[] point(int index, float x, float y) {
    float l = left(), scale = scale();
    for (int slot = 0; slot < pages.length; slot++) {
      int i = indexAt(slot);
      float w = pages[i].width * scale, h = pages[i].height * scale;
      boolean inside = x >= l && x <= l + w && y >= top() && y <= top() + h;
      if (w > 0 && h > 0 && (index == first + i || (index < 0 && inside))) {
        selectedPage = first + i;
        selectionPage.set(l, top(), l + w, top() + h);
        return new float[] {
          Math.max(0, Math.min(1, (x - l) / w)), Math.max(0, Math.min(1, (y - top()) / h))
        };
      }
      l += w;
    }
    return null;
  }

  private boolean selectGesture(MotionEvent e) {
    switch (e.getActionMasked()) {
      case MotionEvent.ACTION_DOWN:
        downX = dragX = e.getX();
        downY = dragY = e.getY();
        selectionStart = point(-1, downX, downY);
        break;
      case MotionEvent.ACTION_MOVE:
        dragX = e.getX();
        dragY = e.getY();
        invalidate();
        break;
      case MotionEvent.ACTION_UP:
        int startPage = selectedPage;
        float[] end = point(regionMode ? startPage : -1, e.getX(), e.getY());
        if (selectionStart != null && end != null) {
          if (regionMode) {
            float[] bounds = {
              Math.min(end[0], selectionStart[0]),
              Math.min(end[1], selectionStart[1]),
              Math.max(end[0], selectionStart[0]),
              Math.max(end[1], selectionStart[1])
            };
            if (bounds[0] < bounds[2] && bounds[1] < bounds[3])
              listener.selectRegion(selectedPage, bounds);
          } else listener.selectText(startPage, selectionStart, selectedPage, end);
        }
        selectText(false);
        break;
      case MotionEvent.ACTION_CANCEL:
        selectText(false);
        break;
    }
    return true;
  }

  void focusPage(int page) {
    focusPage(page, null);
  }

  void focusPage(int page, float[] target) {
    int index = page - first;
    if (index < 0 || index >= pages.length) return;
    float before = 0;
    for (int slot = 0; indexAt(slot) != index; slot++) before += pages[indexAt(slot)].width;
    scrollX = before * scale();
    if (target != null) {
      scrollX += pages[index].width * scale() * target[0];
      scrollY = pages[index].height * scale() * target[1];
    }
    clamp();
    invalidate();
  }

  void clearMatch() {
    markedPage = -1;
    boxes = new float[0];
    facingBoxes = new float[0];
    reveal = false;
    invalidate();
  }

  void highlight(int target, float[] rectangles) {
    markedPage = target;
    boxes = rectangles;
    facingBoxes = new float[0];
    reveal = boxes.length >= 4;
    revealMatch();
    listener.moved();
    invalidate();
  }

  void showSelection(int page, org.json.JSONArray bounds, org.json.JSONArray facing) {
    markedPage = page;
    boxes = rectangles(bounds);
    facingBoxes = facing == null ? new float[0] : rectangles(facing);
    reveal = false;
    invalidate();
  }

  private void revealMatch() {
    int index = markedPage - first;
    if (!reveal || index < 0 || index >= pages.length) return;
    float factor = scale(), left = left(), top = top();
    for (int slot = 0; indexAt(slot) != index; slot++) left += pages[indexAt(slot)].width * factor;
    float width = pages[index].width * factor, height = pages[index].height * factor;
    setBox(0, left, top, width, height);
    if (box.left < 0 || box.right > getWidth()) scrollX += box.centerX() - getWidth() / 2f;
    if (box.top < 0 || box.bottom > getHeight()) scrollY += box.centerY() - getHeight() / 2f;
    clamp();
    reveal = false;
  }

  private void setBox(int i, float left, float top, float width, float height) {
    box.set(
        left + boxes[i] * width,
        top + boxes[i + 1] * height,
        left + boxes[i + 2] * width,
        top + boxes[i + 3] * height);
  }

  boolean adjustView(int key) {
    float step = 48 * getResources().getDisplayMetrics().density;
    switch (key) {
      case android.view.KeyEvent.KEYCODE_DPAD_UP:
        scrollY -= step;
        break;
      case android.view.KeyEvent.KEYCODE_DPAD_DOWN:
        scrollY += step;
        break;
      case android.view.KeyEvent.KEYCODE_DPAD_LEFT:
        scrollX -= step;
        break;
      case android.view.KeyEvent.KEYCODE_DPAD_RIGHT:
        scrollX += step;
        break;
      case android.view.KeyEvent.KEYCODE_PLUS:
      case android.view.KeyEvent.KEYCODE_EQUALS:
      case android.view.KeyEvent.KEYCODE_MINUS:
        zoomAt(
            key == android.view.KeyEvent.KEYCODE_MINUS ? zoom / 1.25f : zoom * 1.25f,
            getWidth() / 2f,
            getHeight() / 2f);
        listener.moved();
        listener.viewportChanged();
        return true;
      default:
        return false;
    }
    clamp();
    invalidate();
    listener.moved();
    return true;
  }

  void fit(boolean page) {
    zoom = 1;
    fitPage = page;
    scrollX = scrollY = 0;
    invalidate();
    listener.moved();
    listener.viewportChanged();
  }

  private float scale() {
    float factor = getWidth() / Math.max(1f, width);
    if (fitPage) factor = Math.min(factor, getHeight() / Math.max(1f, height));
    return Math.max(.001f, factor * zoom);
  }

  private static float centered(float extent, int available) {
    return Math.max(0, (available - extent) / 2f);
  }

  private float top() {
    return centered(height * scale(), getHeight()) - scrollY;
  }

  private float left() {
    return centered(width * scale(), getWidth()) - scrollX;
  }

  private void clamp() {
    float factor = scale();
    scrollX = Math.max(0, Math.min(scrollX, width * factor - getWidth()));
    scrollY = Math.max(0, Math.min(scrollY, height * factor - getHeight()));
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    if (oldW > 0) {
      scrollX *= w / (float) oldW;
      scrollY *= w / (float) oldW;
    }
    clamp();
    listener.moved();
    listener.viewportChanged();
  }

  @Override
  protected void onDraw(Canvas canvas) {
    if (!reported && pages.length > 0) {
      reported = true;
      post(listener::reportFullyDrawn);
    }
    float factor = scale(), left = left(), top = top();
    for (int slot = 0; slot < pages.length; slot++) {
      int logical = indexAt(slot);
      int index = first + logical;
      FixedDocument.PageImage image = pages[logical];
      float right = left + image.width * factor;
      rect.set(left, top, right, top + image.height * factor);
      if (image.bitmap == null) {
        unavailable.setColor(android.graphics.Color.WHITE);
        canvas.drawRect(rect, unavailable);
        unavailable.setColor(android.graphics.Color.DKGRAY);
        float x = (Math.max(0, left) + Math.min(getWidth(), right)) / 2f;
        float y = (Math.max(0, top) + Math.min(getHeight(), rect.bottom)) / 2f;
        canvas.drawText("Page " + (index + 1) + " could not be read", x, y, unavailable);
      } else {
        canvas.drawBitmap(image.bitmap, null, rect, paint);
      }
      java.util.List<float[]> saved = highlights.get(index);
      if (saved != null)
        for (float[] area : saved) {
          for (int i = 0; i + 3 < area.length; i += 4) {
            box.set(
                left + area[i] * rect.width(),
                top + area[i + 1] * rect.height(),
                left + area[i + 2] * rect.width(),
                top + area[i + 3] * rect.height());
            canvas.drawRect(box, annotation);
          }
        }
      float[] selected = index == markedPage ? boxes : facingBoxes;
      if (index == markedPage || index == markedPage + 1) {
        for (int i = 0; i + 3 < selected.length; i += 4) {
          box.set(
              left + selected[i] * rect.width(), top + selected[i + 1] * rect.height(),
              left + selected[i + 2] * rect.width(), top + selected[i + 3] * rect.height());
          canvas.drawRect(box, marker);
        }
      }
      left = right;
    }
    if (selecting && selectionStart != null) {
      if (regionMode) {
        box.set(
            Math.min(downX, dragX),
            Math.min(downY, dragY),
            Math.max(downX, dragX),
            Math.max(downY, dragY));
        if (box.intersect(selectionPage)) {
          canvas.drawRect(box, marker);
          canvas.drawRect(box, selectionOutline);
        }
      } else canvas.drawLine(downX, downY, dragX, dragY, selectionOutline);
    }
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
    if (selecting) return selectGesture(e);
    if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
      pinching = false;
      dragging = false;
      touchZoom = zoom;
    }
    if (e.getPointerCount() > 1) pinching = true;
    pinch.onTouchEvent(e);
    if (e.getActionMasked() == MotionEvent.ACTION_UP
        && !pinching
        && !dragging
        && e.getEventTime() - e.getDownTime() >= ViewConfiguration.getLongPressTimeout()) {
      // A genuine stationary hold keeps the current page and controls unchanged.
      MotionEvent end = MotionEvent.obtain(e);
      end.setAction(MotionEvent.ACTION_CANCEL);
      gestures.onTouchEvent(end);
      end.recycle();
    } else {
      gestures.onTouchEvent(e);
    }
    if (e.getActionMasked() == MotionEvent.ACTION_UP
        || e.getActionMasked() == MotionEvent.ACTION_CANCEL) {
      listener.moved();
      if (pinching && touchZoom != zoom) listener.viewportChanged();
    }
    return true;
  }
}
