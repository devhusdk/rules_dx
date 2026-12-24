module store;

private extern (C) int dx_store_not_linked();

/// Asks a C library that no target links.
///
/// Returns: its answer
int stored()
{
    return dx_store_not_linked();
}

///
@system unittest
{
    assert(stored() == 0, "the store is empty");
}
