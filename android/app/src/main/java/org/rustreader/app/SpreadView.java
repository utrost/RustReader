package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.*;

final class SpreadView extends View {
  private final Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
  private final RectF rect = new RectF();
  private final ScaleGestureDetector pinch;
  private final GestureDetector gestures;
  private FixedDocument.PageImage[] pages = {};
  private float zoom = 1, scrollX, scrollY, width, height;
  private boolean pinching, fitPage;
  private float touchZoom;

  interface Listener {
    void turn(boolean forward);

    void moved();

    void viewportChanged();

    void toggleControls();
  }

  private final Listener listener;

  SpreadView(Context context, Listener listener) {
    super(context);
    this.listener = listener;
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
                return true;
              }

              @Override
              public boolean onScroll(MotionEvent a, MotionEvent b, float dx, float dy) {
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
              public boolean onSingleTapConfirmed(MotionEvent e) {
                if (!pinching) {
                  float x = e.getX() / Math.max(1, getWidth());
                  if (x >= 0.4f && x <= 0.6f) listener.toggleControls();
                  else listener.turn(x >= 0.5f);
                }
                return true;
              }

              @Override
              public boolean onDoubleTap(MotionEvent e) {
                zoomAt(zoom == 1 ? 2 : 1, e.getX(), e.getY());
                listener.moved();
                listener.viewportChanged();
                return true;
              }
            });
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

  void show(FixedDocument.PageImage[] images, float level, float x, float y, boolean fit) {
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
    invalidate();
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
    float factor = scale(), left = left(), top = top();
    for (FixedDocument.PageImage image : pages) {
      float right = left + image.width * factor;
      rect.set(left, top, right, top + image.height * factor);
      canvas.drawBitmap(image.bitmap, null, rect, paint);
      left = right;
    }
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
    if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
      pinching = false;
      touchZoom = zoom;
    }
    if (e.getPointerCount() > 1) pinching = true;
    pinch.onTouchEvent(e);
    gestures.onTouchEvent(e);
    if (e.getActionMasked() == MotionEvent.ACTION_UP
        || e.getActionMasked() == MotionEvent.ACTION_CANCEL) {
      listener.moved();
      if (pinching && touchZoom != zoom) listener.viewportChanged();
    }
    return true;
  }
}
