package com.lkjsxc.lkjmc.common;

/**
 * The one colour and symbol convention for every line a player reads in game.
 *
 * <p>Colour is never the only signal: each tone also has a leading symbol, so the text stays
 * understandable for colour-blind players and in chat clients that drop colour.
 */
public enum Tone {
  /** Neutral information and instructions. */
  INFO(0x8FD3FF, "•"),
  /** Something worked or the player arrived. */
  SUCCESS(0x6EE7A0, "✔"),
  /** Something is in progress and the player only has to wait. */
  WAIT(0xFFD166, "…"),
  /** Something did not work but nothing is wrong with the player's account. */
  WARN(0xFFB454, "!"),
  /** The request failed. */
  ERROR(0xFF6B6B, "✖");

  /** Colour of the brand tag in front of every chat line. */
  public static final int BRAND_RGB = 0x7C8CFF;
  /** Colour of secondary text such as hints and list details. */
  public static final int MUTED_RGB = 0xA8A8B3;
  /** Colour of clickable text. */
  public static final int ACTION_RGB = 0x5CE1E6;
  /** Brand tag used in front of chat lines. */
  public static final String BRAND = "lkjmc";

  private final int rgb;
  private final String symbol;

  Tone(int rgb, String symbol) {
    this.rgb = rgb;
    this.symbol = symbol;
  }

  public int rgb() {
    return rgb;
  }

  public String symbol() {
    return symbol;
  }
}
