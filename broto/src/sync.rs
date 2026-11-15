use std::io::{BufRead, Read, Write};

pub use broto_derive::{Decode, Encode};

use crate::Result;

/// Encodes a value to a writer.
pub trait Encode {
    /// Encodes the value to the writer.
    /// Returns the number of bytes written or an [`Error`].
    fn encode<W>(&self, writer: &mut W) -> Result<usize>
    where
        W: Write;
}

/// Decodes a value from a reader.
pub trait Decode {
    /// Decodes the value from the reader.
    /// Returns the decoded value or an [`Error`].
    fn decode<R>(reader: &mut R) -> Result<Self>
    where
        Self: Sized,
        R: Read;
}

/// Extension trait adding [`DecodeExt::messages`] to any [`BufRead`].
pub trait DecodeExt: BufRead {
    /// Iterates over successive `T`s decoded from this reader, ending
    /// cleanly at end-of-stream, or short-circuiting with `Some(Err(_))`
    /// on a decode failure (including a truncated final message) — the
    /// iterator produces no further items after an `Err`.
    ///
    /// Each iteration peeks via [`BufRead::fill_buf`] before decoding: an
    /// empty peek means a clean end-of-stream (`None`, iteration ends);
    /// a non-empty peek means a message is expected, and running out of
    /// bytes partway through it is a genuine [`Error`], never treated as
    /// "no more messages."
    ///
    /// ```no_run
    /// # use std::io::BufReader;
    /// # use broto::DecodeExt;
    /// # fn example<T: broto::Decode>(stream: std::net::TcpStream) -> broto::Result<()> {
    /// let mut reader = BufReader::new(stream);
    /// for message in reader.messages::<T>() {
    ///     let message = message?;
    ///     // handle message
    /// }
    /// # Ok(())
    /// # }
    /// ```
    fn messages<T>(&mut self) -> impl Iterator<Item = Result<T>> + '_
    where
        T: Decode,
        Self: Sized,
    {
        let mut done = false;
        std::iter::from_fn(move || {
            if done {
                return None;
            }

            let peek = match self.fill_buf() {
                Ok(peek) => peek,
                Err(err) => {
                    done = true;
                    return Some(Err(err.into()));
                }
            };

            if peek.is_empty() {
                done = true;
                return None;
            }

            match T::decode(self) {
                Ok(value) => Some(Ok(value)),
                Err(err) => {
                    done = true;
                    Some(Err(err))
                }
            }
        })
    }
}

impl<R> DecodeExt for R where R: BufRead {}

/// Encodes `items` like `Vec<T>`, failing with [`Error::LengthExceedsBound`]
/// if there are more than `max`. Used by `#[bound(max)]`.
#[doc(hidden)]
pub fn encode_bounded_vec<T, W>(items: &[T], max: u16, writer: &mut W) -> Result<usize>
where
    T: Encode,
    W: Write,
{
    if items.len() > max as usize {
        return Err(crate::Error::LengthExceedsBound {
            len: items.len(),
            max,
        });
    }
    let mut total = (items.len() as u16).encode(writer)?;
    for item in items {
        total += item.encode(writer)?;
    }
    Ok(total)
}

/// Decodes a `Vec<T>`, rejecting a length above `max` before allocating.
/// Used by `#[bound(max)]`.
#[doc(hidden)]
pub fn decode_bounded_vec<T, R>(reader: &mut R, max: u16) -> Result<Vec<T>>
where
    T: Decode,
    R: Read,
{
    let len = u16::decode(reader)?;
    if len > max {
        return Err(crate::Error::LengthExceedsBound {
            len: len as usize,
            max,
        });
    }
    let mut vec = Vec::with_capacity(len as usize);
    for _ in 0..len {
        vec.push(T::decode(reader)?);
    }
    Ok(vec)
}

mod bool_impl {
    use std::io::{Read, Write};

    use crate::{
        Error, Result,
        sync::{Decode, Encode},
    };

    impl Encode for bool {
        fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            (*self as u8).encode(writer)
        }
    }

    impl Decode for bool {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            match u8::decode(reader)? {
                0 => Ok(false),
                1 => Ok(true),
                other => Err(Error::InvalidBool(other)),
            }
        }
    }
}

mod array {
    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    /// Arrays have a fixed length, so no length prefix is written.
    impl<T: Encode, const N: usize> Encode for [T; N] {
        fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            let mut total = 0;
            for item in self {
                total += item.encode(writer)?;
            }
            Ok(total)
        }
    }

    impl<T: Decode, const N: usize> Decode for [T; N] {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let mut items = Vec::with_capacity(N);
            for _ in 0..N {
                items.push(T::decode(reader)?);
            }
            Ok(items
                .try_into()
                .unwrap_or_else(|_| unreachable!("exactly N items were decoded")))
        }
    }
}

mod unit {

    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl Decode for () {
        fn decode<R>(_reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            Ok(())
        }
    }

    impl Encode for () {
        fn encode<W>(&self, _writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            Ok(0)
        }
    }
}

mod tuple {
    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl<T> Decode for (T,)
    where
        T: Decode,
    {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let t = T::decode(reader)?;
            Ok((t,))
        }
    }

    impl<T> Encode for (T,)
    where
        T: Encode,
    {
        fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            let (t,) = self;
            t.encode(writer)
        }
    }

    impl<T, U> Decode for (T, U)
    where
        T: Decode,
        U: Decode,
    {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let t = T::decode(reader)?;
            let u = U::decode(reader)?;
            Ok((t, u))
        }
    }

    impl<T, U> Encode for (T, U)
    where
        T: Encode,
        U: Encode,
    {
        fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            let (t, u) = self;
            t.encode(writer)?;
            u.encode(writer)
        }
    }
}

mod numbers {

    macro_rules! decode {
        ($t:ty) => {
            impl Decode for $t {
                fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: Read,
                {
                    let mut buf = [0u8; std::mem::size_of::<$t>()];
                    reader.read_exact(&mut buf)?;
                    Ok(<$t>::from_be_bytes(buf))
                }
            }
        };
    }

    macro_rules! encode {
        ($t:ty) => {
            impl Encode for $t {
                fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: Write,
                {
                    writer.write_all(&self.to_be_bytes())?;
                    Ok(std::mem::size_of::<$t>())
                }
            }
        };
    }

    mod unsigned {

        use std::io::{Read, Write};

        use crate::{
            Result,
            sync::{Decode, Encode},
        };

        decode!(u8);
        decode!(u16);
        decode!(u32);
        decode!(u64);
        decode!(u128);
        decode!(usize);

        encode!(u8);
        encode!(u16);
        encode!(u32);
        encode!(u64);
        encode!(u128);
        encode!(usize);
    }

    mod signed {

        use std::io::{Read, Write};

        use crate::{
            Result,
            sync::{Decode, Encode},
        };

        decode!(i8);
        decode!(i16);
        decode!(i32);
        decode!(i64);
        decode!(i128);
        decode!(isize);

        encode!(i8);
        encode!(i16);
        encode!(i32);
        encode!(i64);
        encode!(i128);
        encode!(isize);
    }

    mod floats {

        use std::io::{Read, Write};

        use crate::{
            Result,
            sync::{Decode, Encode},
        };

        decode!(f32);
        decode!(f64);

        encode!(f32);
        encode!(f64);
    }
}

mod string {

    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl Decode for String {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let mut buf = [0u8; 2];
            reader.read_exact(&mut buf)?;
            let str_len = u16::from_be_bytes(buf) as usize;
            let mut bytes = vec![0u8; str_len];
            reader.read_exact(&mut bytes)?;
            let str = String::from_utf8_lossy(&bytes);
            Ok(str.to_string())
        }
    }

    impl Encode for String {
        fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: Write,
        {
            let bytes = self.as_bytes();
            let len = (bytes.len() as u16).to_be_bytes();
            buf.write_all(&len)?;
            buf.write_all(bytes)?;
            Ok(2 + bytes.len())
        }
    }
}

mod options {

    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl<T> Decode for Option<T>
    where
        T: Decode,
    {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let mut buf = [0u8; 1];
            reader.read_exact(&mut buf)?;
            if buf[0] == 0 {
                Ok(None)
            } else {
                let value = T::decode(reader)?;
                Ok(Some(value))
            }
        }
    }

    impl<T> Encode for Option<T>
    where
        T: Encode,
    {
        fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: Write,
        {
            match self {
                None => {
                    buf.write_all(&[0])?;
                    Ok(1)
                }
                Some(value) => {
                    buf.write_all(&[1])?;
                    value.encode(buf)
                }
            }
        }
    }
}

mod result {

    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl<T, E> Decode for std::result::Result<T, E>
    where
        T: Decode,
        E: Decode,
    {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let mut buf = [0u8; 1];
            reader.read_exact(&mut buf)?;
            if buf[0] == 0 {
                let value = T::decode(reader)?;
                Ok(Ok(value))
            } else {
                let value = E::decode(reader)?;
                Ok(Err(value))
            }
        }
    }

    impl<T, E> Encode for std::result::Result<T, E>
    where
        T: Encode,
        E: Encode,
    {
        fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: Write,
        {
            match self {
                Ok(value) => {
                    buf.write_all(&[0])?;
                    value.encode(buf)
                }
                Err(value) => {
                    buf.write_all(&[1])?;
                    value.encode(buf)
                }
            }
        }
    }
}

mod vec {

    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, Encode},
    };

    impl<T: Encode> Encode for Vec<T> {
        fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: Write,
        {
            let mut total = 0;
            let len =
                u16::try_from(self.len()).map_err(|_| crate::Error::LengthOverflow(self.len()))?;
            total += len.encode(writer)?;
            for item in self {
                total += item.encode(writer)?;
            }
            Ok(total)
        }
    }

    impl<T: Decode> Decode for Vec<T> {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let len = u16::decode(reader)? as usize;
            let mut vec = Vec::with_capacity(len);
            for _ in 0..len {
                vec.push(T::decode(reader)?);
            }
            Ok(vec)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Decode, Encode};
    use crate::Error;

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Bounded {
        flag: bool,
        #[bound(2)]
        items: Vec<u8>,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    enum BoundedEnum {
        Batch(#[bound(1)] Vec<bool>),
    }

    #[test]
    fn bool_roundtrip() {
        let mut buf = Vec::new();
        true.encode(&mut buf).unwrap();
        false.encode(&mut buf).unwrap();
        assert_eq!(buf, [1, 0]);
        let mut r = &buf[..];
        assert!(bool::decode(&mut r).unwrap());
        assert!(!bool::decode(&mut r).unwrap());
    }

    #[test]
    fn bool_invalid_byte() {
        assert!(matches!(
            bool::decode(&mut &[2u8][..]),
            Err(Error::InvalidBool(2))
        ));
    }

    #[test]
    fn bound_within_roundtrips() {
        let msg = Bounded {
            flag: true,
            items: vec![1, 2],
        };
        let mut buf = Vec::new();
        msg.encode(&mut buf).unwrap();
        assert_eq!(Bounded::decode(&mut &buf[..]).unwrap(), msg);
    }

    #[test]
    fn bound_encode_over_fails() {
        let msg = Bounded {
            flag: false,
            items: vec![1, 2, 3],
        };
        assert!(matches!(
            msg.encode(&mut Vec::new()),
            Err(Error::LengthExceedsBound { len: 3, max: 2 })
        ));
    }

    #[test]
    fn bound_decode_over_fails() {
        // flag=0, len=3: rejected from the length alone, before any element is read.
        let wire = [0u8, 0, 3];
        assert!(matches!(
            Bounded::decode(&mut &wire[..]),
            Err(Error::LengthExceedsBound { len: 3, max: 2 })
        ));
    }

    #[test]
    fn bound_on_enum_variant_field() {
        let ev = BoundedEnum::Batch(vec![true]);
        let mut buf = Vec::new();
        ev.encode(&mut buf).unwrap();
        assert_eq!(BoundedEnum::decode(&mut &buf[..]).unwrap(), ev);
        assert!(
            BoundedEnum::Batch(vec![true, false])
                .encode(&mut Vec::new())
                .is_err()
        );
    }

    #[test]
    fn array_roundtrip_without_length_prefix() {
        let arr = [1u16, 2, 3];
        let mut buf = Vec::new();
        assert_eq!(arr.encode(&mut buf).unwrap(), 6);
        assert_eq!(buf, [0, 1, 0, 2, 0, 3]);
        assert_eq!(<[u16; 3]>::decode(&mut &buf[..]).unwrap(), arr);
    }

    #[test]
    fn array_large_and_empty() {
        let big = [7u8; 1000];
        let mut buf = Vec::new();
        big.encode(&mut buf).unwrap();
        assert_eq!(<[u8; 1000]>::decode(&mut &buf[..]).unwrap(), big);

        let empty: [u8; 0] = [];
        assert_eq!(empty.encode(&mut Vec::new()).unwrap(), 0);
        assert_eq!(<[u8; 0]>::decode(&mut &[][..]).unwrap(), empty);
    }

    #[test]
    fn array_truncated_input_errors() {
        assert!(<[u32; 2]>::decode(&mut &[0u8; 7][..]).is_err());
    }
}
