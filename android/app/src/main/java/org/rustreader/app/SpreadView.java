package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.*;

final class SpreadView extends View {
  private final Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
  private final RectF rect = new RectF(), box = new RectF();
  private final Paint marker = new Paint();
  private float[] boxes = {};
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
                listener.turn(dx < 0);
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
    if (x >= 0.4f && x <= 0.6f) listener.toggleControls();
    else listener.turn(x >= 0.5f);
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

  void highlight(int target, float[] rectangles) {
    markedPage = target;
    boxes = rectangles;
    reveal = boxes.length >= 4;
    revealMatch();
    listener.moved();
    invalidate();
  }

  private void revealMatch() {
    int index = markedPage - first;
    if (!reveal || index < 0 || index >= pages.length) return;
    float factor = scale(), left = left(), top = top();
    for (int i = 0; i < index; i++) left += pages[i].width * factor;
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
    int index = first;
    for (FixedDocument.PageImage image : pages) {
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
      if (index++ == markedPage) {
        for (int i = 0; i + 3 < boxes.length; i += 4) {
          setBox(i, left, top, rect.width(), rect.height());
          canvas.drawRect(box, marker);
        }
      }
      left = right;
    }
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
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
