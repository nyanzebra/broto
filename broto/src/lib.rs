#[cfg(all(feature = "async", not(feature = "sync")))]
mod r#async;
#[cfg(all(feature = "async", not(feature = "sync")))]
pub use r#async::*;
#[cfg(all(feature = "sync", not(feature = "async")))]
mod sync;
#[cfg(all(feature = "sync", not(feature = "async")))]
pub use sync::*;

/// `broto` error types.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// On an invalid discriminant, decoding returns `Error::InvalidDiscriminant(discriminant)`,
    /// where `discriminant` is the invalid discriminant value.
    ///
    /// What is considered valid depends on the `#[tag(...)]` attributes used on the enum.
    ///
    /// For example:
    ///
    /// ```ignore
    /// #[derive(broto::Encode, broto::Decode)]
    /// enum Shape {
    ///   Circle,
    ///   Square,
    ///   Triangle,
    ///   Rhombus,
    /// }
    /// ```
    ///
    /// `Shape` (no tags, discriminants `0..=3`), the range is `0..=3`.
    ///
    /// With a tagged `enum`:
    /// ```ignore
    /// #[derive(broto::Encode, broto::Decode)]
    /// enum Status {
    ///   Ok,
    ///   #[tag(100)]
    ///   Retry,
    ///   Failed,
    /// }
    /// ```
    /// `Status` above has (`Ok = 0`, `Retry = 100`, `Failed = 2`),
    /// any value outside this range is considered invalid.
    #[error("Invalid discriminant '{0}'")]
    InvalidDiscriminant(u8),

    /// Encoding a `Vec<T>` with more than `u16::MAX` elements returns `Error::LengthOverflow(len)`.
    #[error("Length '{0}' exceeds u16::MAX")]
    LengthOverflow(usize),

    /// Decoding a `bool` that is neither `0` nor `1` returns `Error::InvalidBool(value)`.
    #[error("Invalid bool '{0}'")]
    InvalidBool(u8),

    /// A [`Bounded`] collection had more than `max` elements (or bytes, for a `String`),
    /// either when encoding or as the length read while decoding.
    #[error("Length '{len}' exceeds bound '{max}'")]
    LengthExceedsBound { len: usize, max: usize },

    /// IO errors are returned as `Error::IO(std::io::Error)`.
    #[error("IO '{0}'")]
    IO(#[from] std::io::Error),
}

/// Returned by `Bounded::try_from` when the collection is longer than the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Length '{len}' exceeds bound '{max}'")]
pub struct BoundExceeded {
    /// The limit `N` of the [`Bounded`] type.
    pub max: usize,
    /// The length of the rejected collection.
    pub len: usize,
}

/// A collection with a length that is checked against a limit.
#[doc(hidden)]
#[allow(clippy::len_without_is_empty)]
pub trait Collection {
    fn len(&self) -> usize;
}

/// A `Vec<T>`, `String`, map or set holding at most `N` elements (bytes for `String`).
///
/// Encoding more than `N` elements, or decoding a length above `N` (checked before
/// allocating), returns [`Error::LengthExceedsBound`]. The wire format is the same
/// as the underlying collection's. `N` is any `usize` const, e.g.
/// `Bounded<Vec<u8>, MAX_TEMPLATE_LEN>`.
///
/// It derefs to `C`, can be built with `TryFrom<C>` and converted back with `Into<C>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Bounded<C, const N: usize>(C);

impl<C, const N: usize> Bounded<C, N> {
    /// Returns the underlying collection.
    pub fn into_inner(self) -> C {
        self.0
    }
}

impl<C, const N: usize> std::ops::Deref for Bounded<C, N> {
    type Target = C;

    fn deref(&self) -> &C {
        &self.0
    }
}

macro_rules! collection {
    ($([$($g:tt)*] $t:ty),* $(,)?) => {$(
        impl<$($g)*> Collection for $t {
            fn len(&self) -> usize {
                <$t>::len(self)
            }
        }

        impl<$($g)*, const N: usize> TryFrom<$t> for Bounded<$t, N> {
            type Error = BoundExceeded;

            fn try_from(value: $t) -> std::result::Result<Self, BoundExceeded> {
                let len = Collection::len(&value);
                if len > N {
                    return Err(BoundExceeded { max: N, len });
                }
                Ok(Self(value))
            }
        }

        impl<$($g)*, const N: usize> From<Bounded<$t, N>> for $t {
            fn from(value: Bounded<$t, N>) -> Self {
                value.0
            }
        }
    )*};
}

collection! {
    [T] Vec<T>,
    [K, V, S] std::collections::HashMap<K, V, S>,
    [K, V] std::collections::BTreeMap<K, V>,
    [T, S] std::collections::HashSet<T, S>,
    [T] std::collections::BTreeSet<T>,
}

impl Collection for String {
    fn len(&self) -> usize {
        String::len(self)
    }
}

impl<const N: usize> TryFrom<String> for Bounded<String, N> {
    type Error = BoundExceeded;

    fn try_from(value: String) -> std::result::Result<Self, BoundExceeded> {
        let len = value.len();
        if len > N {
            return Err(BoundExceeded { max: N, len });
        }
        Ok(Self(value))
    }
}

impl<const N: usize> From<Bounded<String, N>> for String {
    fn from(value: Bounded<String, N>) -> Self {
        value.0
    }
}

/// A convenience type alias for `std::result::Result<T, Error>`.
/// Where Error is [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
