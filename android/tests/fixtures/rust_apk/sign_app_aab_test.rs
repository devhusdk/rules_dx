#[cfg(test)]
mod sign_aab_support;
#[cfg(test)]
mod sign_support;

#[cfg(test)]
mod tests {
    use crate::sign_aab_support::Bundle;

    #[test]
    fn signs_and_verifies() {
        let scratch = dx_test_scratch::tempdir("sign");
        let work = scratch.path();
        Bundle::new(work).signs_and_verifies(work);
    }
}
