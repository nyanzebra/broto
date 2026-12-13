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

/// A collection that can be decoded once its length prefix has been read.
#[doc(hidden)]
pub trait DecodeItems: crate::Collection + Sized {
    fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
    where
        R: Read;
}

impl<C, const N: usize> Encode for crate::Bounded<C, N>
where
    C: Encode + crate::Collection,
{
    fn encode<W>(&self, writer: &mut W) -> Result<usize>
    where
        W: Write,
    {
        let len = crate::Collection::len(&**self);
        if len > N {
            return Err(crate::Error::LengthExceedsBound { len, max: N });
        }
        (**self).encode(writer)
    }
}

impl<C, const N: usize> Decode for crate::Bounded<C, N>
where
    C: DecodeItems,
{
    fn decode<R>(reader: &mut R) -> Result<Self>
    where
        R: Read,
    {
        let len = u16::decode(reader)? as usize;
        if len > N {
            return Err(crate::Error::LengthExceedsBound { len, max: N });
        }
        Ok(Self(C::decode_items(reader, len)?))
    }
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
        sync::{Decode, DecodeItems, Encode},
    };

    impl DecodeItems for String {
        fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
        where
            R: Read,
        {
            let mut bytes = vec![0u8; len];
            reader.read_exact(&mut bytes)?;
            Ok(String::from_utf8_lossy(&bytes).to_string())
        }
    }

    impl Decode for String {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let len = u16::decode(reader)? as usize;
            String::decode_items(reader, len)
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
        sync::{Decode, DecodeItems, Encode},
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

    impl<T: Decode> DecodeItems for Vec<T> {
        fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
        where
            R: Read,
        {
            let mut vec = Vec::with_capacity(len);
            for _ in 0..len {
                vec.push(T::decode(reader)?);
            }
            Ok(vec)
        }
    }

    impl<T: Decode> Decode for Vec<T> {
        fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: Read,
        {
            let len = u16::decode(reader)? as usize;
            Vec::decode_items(reader, len)
        }
    }
}

mod maps_and_sets {
    use std::{
        collections::{BTreeMap, BTreeSet, HashMap, HashSet},
        hash::{BuildHasher, Hash},
    };
    use std::io::{Read, Write};

    use crate::{
        Result,
        sync::{Decode, DecodeItems, Encode},
    };

    fn prefix(len: usize) -> Result<u16> {
        u16::try_from(len).map_err(|_| crate::Error::LengthOverflow(len))
    }

    // Entries are written back to back after a `u16` length, like `Vec<T>`.
    // Hash-based collections are written in iteration order.
    macro_rules! map {
        ($t:ty, [$($g:tt)*], [$($b:tt)*]) => {
            impl<$($g)*> Encode for $t
            where
                K: Encode,
                V: Encode,
            {
                fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: Write,
                {
                    let mut total = prefix(self.len())?.encode(writer)?;
                    for (key, value) in self {
                        total += key.encode(writer)?;
                        total += value.encode(writer)?;
                    }
                    Ok(total)
                }
            }

            impl<$($g)*> DecodeItems for $t
            where
                K: Decode $($b)*,
                V: Decode,
            {
                fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
                where
                    R: Read,
                {
                    let mut map = <$t>::default();
                    for _ in 0..len {
                        let key = K::decode(reader)?;
                        let value = V::decode(reader)?;
                        map.insert(key, value);
                    }
                    Ok(map)
                }
            }

            impl<$($g)*> Decode for $t
            where
                K: Decode $($b)*,
                V: Decode,
            {
                fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: Read,
                {
                    let len = u16::decode(reader)? as usize;
                    <$t>::decode_items(reader, len)
                }
            }
        };
    }

    macro_rules! set {
        ($t:ty, [$($g:tt)*], [$($b:tt)*]) => {
            impl<$($g)*> Encode for $t
            where
                T: Encode,
            {
                fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: Write,
                {
                    let mut total = prefix(self.len())?.encode(writer)?;
                    for item in self {
                        total += item.encode(writer)?;
                    }
                    Ok(total)
                }
            }

            impl<$($g)*> DecodeItems for $t
            where
                T: Decode $($b)*,
            {
                fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
                where
                    R: Read,
                {
                    let mut set = <$t>::default();
                    for _ in 0..len {
                        set.insert(T::decode(reader)?);
                    }
                    Ok(set)
                }
            }

            impl<$($g)*> Decode for $t
            where
                T: Decode $($b)*,
            {
                fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: Read,
                {
                    let len = u16::decode(reader)? as usize;
                    <$t>::decode_items(reader, len)
                }
            }
        };
    }

    map!(HashMap<K, V, S>, [K, V, S: BuildHasher + Default], [+ Eq + Hash]);
    map!(BTreeMap<K, V>, [K, V], [+ Ord]);
    set!(HashSet<T, S>, [T, S: BuildHasher + Default], [+ Eq + Hash]);
    set!(BTreeSet<T>, [T], [+ Ord]);
}

#[cfg(test)]
mod tests {
    use super::{Decode, Encode};
    use crate::{BoundExceeded, Bounded, Error};
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    const MAX: usize = 2;

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Packet {
        flag: bool,
        items: Bounded<Vec<u8>, MAX>,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    enum Event {
        Batch(Bounded<Vec<bool>, 1>),
        Named { name: Bounded<String, 3> },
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

    fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: T) -> Vec<u8> {
        let mut buf = Vec::new();
        value.encode(&mut buf).unwrap();
        assert_eq!(T::decode(&mut &buf[..]).unwrap(), value);
        buf
    }

    #[test]
    fn bounded_within_roundtrips_with_unchanged_wire_format() {
        let items: Bounded<Vec<u8>, MAX> = vec![1, 2].try_into().unwrap();
        let buf = roundtrip(Packet { flag: true, items });
        assert_eq!(buf, [1, 0, 2, 1, 2]);
    }

    #[test]
    fn bounded_encode_over_fails() {
        // Only reachable from inside the crate, since the field is private.
        let over = Bounded::<Vec<u8>, 2>(vec![1, 2, 3]);
        assert!(matches!(
            over.encode(&mut Vec::new()),
            Err(Error::LengthExceedsBound { len: 3, max: 2 })
        ));
    }

    #[test]
    fn bounded_decode_over_fails_before_reading_items() {
        // flag=0, len=3: rejected from the length alone, no elements follow.
        let wire = [0u8, 0, 3];
        assert!(matches!(
            Packet::decode(&mut &wire[..]),
            Err(Error::LengthExceedsBound { len: 3, max: 2 })
        ));
    }

    #[test]
    fn bounded_try_from_reports_limit_and_length() {
        assert_eq!(
            Bounded::<Vec<u8>, 2>::try_from(vec![1, 2, 3]),
            Err(BoundExceeded { max: 2, len: 3 })
        );
        assert_eq!(
            Bounded::<String, 2>::try_from("abc".to_string()),
            Err(BoundExceeded { max: 2, len: 3 })
        );
        let ok = Bounded::<String, 3>::try_from("abc".to_string()).unwrap();
        assert_eq!(ok.len(), 3);
        assert_eq!(String::from(ok), "abc");
    }

    #[test]
    fn bounded_in_enum_option_result_and_tuple() {
        roundtrip(Event::Batch(vec![true].try_into().unwrap()));
        roundtrip(Event::Named {
            name: "abc".to_string().try_into().unwrap(),
        });
        let v: Bounded<Vec<u8>, 2> = vec![1].try_into().unwrap();
        roundtrip(Some(v.clone()));
        roundtrip((v.clone(), v.clone()));
        roundtrip(Ok::<_, Bounded<String, 1>>(v));
        assert!(matches!(
            Option::<Bounded<Vec<u8>, 1>>::decode(&mut &[1u8, 0, 2, 0, 0][..]),
            Err(Error::LengthExceedsBound { len: 2, max: 1 })
        ));
    }

    #[test]
    fn maps_and_sets_roundtrip_bounded() {
        roundtrip(BTreeMap::from([(1u8, 2u16), (3, 4)]));
        roundtrip(BTreeSet::from([1u8, 2]));
        roundtrip(HashMap::from([(1u8, true)]));
        roundtrip(HashSet::from([7u32]));
        let m: Bounded<BTreeMap<u8, u8>, 1> = BTreeMap::from([(1, 2)]).try_into().unwrap();
        assert_eq!(roundtrip(m), [0, 1, 1, 2]);
        let wire = [0u8, 2, 1, 2, 3, 4];
        assert!(matches!(
            Bounded::<BTreeMap<u8, u8>, 1>::decode(&mut &wire[..]),
            Err(Error::LengthExceedsBound { len: 2, max: 1 })
        ));
        assert!(matches!(
            Bounded::<HashSet<u8>, 1>::decode(&mut &wire[..]),
            Err(Error::LengthExceedsBound { len: 2, max: 1 })
        ));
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
