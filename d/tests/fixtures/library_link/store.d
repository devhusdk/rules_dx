module store;

extern (C) int dx_store_not_linked();

/// Returns what the C library this program does not link would answer.
int stored()
{
    return dx_store_not_linked();
}
