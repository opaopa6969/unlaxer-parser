//! How Java's `UBNFMapper` reads a UBNF source, for the authoring server and for
//! `unlaxer check` (#1146). Java keywords need no word boundary (`tokenA` is
//! `token A`); the recognizer here establishes where Java ends them.
pub mod failure;
pub mod text;
