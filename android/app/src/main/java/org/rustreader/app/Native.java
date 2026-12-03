package org.rustreader.app;

import java.io.IOException;

final class Native {
  static {
    System.loadLibrary("rustreader_android");
  }

  static native long openPdf(int fd, String library) throws IOException;

  static native String pdfInfo(long book, boolean contents) throws IOException;

  static native String pdfText(long book, int page) throws IOException;

  static native float[] pdfMatch(long book, int page, String term, int occurrence)
      throws IOException;

  static native long openComic(int fd, boolean zip, String cache) throws IOException;

  static native String comicInfo(long book, boolean details) throws IOException;

  static native byte[] comicPage(long book, int index) throws IOException;

  static native long open(int fd) throws IOException;

  static native String outline(long book) throws IOException;

  static native String chapter(long book, int chapter) throws IOException;

  static native String readChapter(long book, int chapter, String fragment) throws IOException;

  static native String figures(long book) throws IOException;

  static native byte[] figure(long book, int chapter, int index) throws IOException;

  static native int[] pageItems(int[] starts, int[] figures, int length, boolean only);

  static native int[] pages(int[] ends, int[] bottoms, int height, int[] headings);

  static native void close(long book);

  private Native() {}
}
