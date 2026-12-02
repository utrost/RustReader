package org.rustreader.app;

import android.graphics.Typeface;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.style.CharacterStyle;
import android.text.style.RelativeSizeSpan;
import android.text.style.StyleSpan;
import org.json.*;

// Native offsets have already been translated to Android's UTF-16 text units.
final class ChapterText {
  static final class Link extends CharacterStyle {
    final int chapter;
    final String fragment;

    Link(JSONArray target) throws JSONException {
      chapter = target.getInt(0);
      fragment = target.getString(1);
    }

    @Override
    public void updateDrawState(TextPaint paint) {
      paint.setUnderlineText(true);
    }
  }

  final SpannableString text;
  final int[] offsets, headings;
  final String[] captions;
  final boolean imageOnly;
  final int anchor;

  ChapterText(String source) {
    text = new SpannableString(source);
    offsets = headings = new int[0];
    captions = new String[0];
    imageOnly = false;
    anchor = 0;
  }

  ChapterText(String source, JSONObject metadata) throws JSONException {
    text = new SpannableString(source);
    JSONArray blocks = metadata.getJSONArray("headings");
    headings = new int[blocks.length()];
    for (int i = 0; i < headings.length; i++) headings[i] = blocks.getInt(i);
    JSONArray figures = metadata.getJSONArray("figures");
    offsets = new int[figures.length()];
    captions = new String[figures.length()];
    for (int i = 0; i < offsets.length; i++) {
      JSONArray entry = figures.getJSONArray(i);
      offsets[i] = entry.getInt(0);
      captions[i] = entry.getString(1);
    }
    imageOnly = metadata.getBoolean("imageOnly");
    anchor = metadata.optInt("anchor");
    JSONArray spans = metadata.getJSONArray("spans"), links = metadata.getJSONArray("links");
    for (int i = 0; i < spans.length(); i++) {
      JSONArray entry = spans.getJSONArray(i);
      int start = entry.getInt(0), end = entry.getInt(1);
      int style = entry.getInt(2), heading = entry.getInt(3), link = entry.getInt(4);
      if (start < 0 || start >= end || end > text.length())
        throw new JSONException("Invalid EPUB text range");
      if (style != Typeface.NORMAL) add(new StyleSpan(style), start, end);
      if (heading > 0)
        add(new RelativeSizeSpan(heading == 1 ? 1.35f : heading == 2 ? 1.22f : 1.10f), start, end);
      if (link >= 0) add(new Link(links.getJSONArray(link)), start, end);
    }
  }

  private void add(Object style, int start, int end) {
    text.setSpan(style, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
  }
}
