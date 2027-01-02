package kbato.voxel;

/** What sets this game apart from the others that share these files. */
final class Game {
    /** Ways the touch stick can point. */
    static final int SIDEWAYS = 0, FOUR_WAYS = 1, ANY_WAY = 2;

    static final String ZIP = "digdug.zip";
    static final String NEEDS = "Dig Dug needs your own arcade ROMs (MAME set digdug, Rev 2).";
    static final String BUTTON = "PUMP";
    static final int STICK = ANY_WAY;
    /** How far the stick goes. */
    static final int STICK_REACH = 52;
    static final int SAMPLE_RATE = 44100;

    private Game() {}
}
