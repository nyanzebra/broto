pub use broto_derive::{Decode, Encode};

use futures::{AsyncBufReadExt as _, Stream};
// Need to re-export for derives.
pub use futures_io::{AsyncBufRead, AsyncRead, AsyncWrite};

use crate::Result;

/// Encodes a value to a writer.
pub trait Encode {
    /// Encodes the value to the writer.
    /// Returns the number of bytes written or an [`Error`].
    fn encode<W>(&self, writer: &mut W) -> impl Future<Output = Result<usize>>
    where
        W: AsyncWrite + Unpin;
}

/// Decodes a value from a reader.
pub trait Decode {
    /// Decodes the value from the reader.
    /// Returns the decoded value or an [`Error`].
    fn decode<R>(reader: &mut R) -> impl Future<Output = Result<Self>>
    where
        Self: Sized,
        R: AsyncRead + Unpin;
}

/// Extension trait adding [`DecodeExt::messages`] to any [`AsyncBufRead`].
pub trait DecodeExt: AsyncBufRead + Unpin {
    /// Streams successive `T`s decoded from this reader, ending cleanly at
    /// end-of-stream, or short-circuiting with `Some(Err(_))` on a decode
    /// failure (including a truncated final message) — the stream produces
    /// no further items after an `Err`.
    ///
    /// Each iteration peeks via [`AsyncBufReadExt::fill_buf`] before
    /// decoding: an empty peek means a clean end-of-stream (stream ends);
    /// a non-empty peek means a message is expected, and running out of
    /// bytes partway through it is a genuine [`Error`], never treated as
    /// "no more messages."
    ///
    /// ```no_run
    /// # use futures::StreamExt;
    /// # use broto::DecodeExt;
    /// # async fn example<T: broto::Decode>(mut reader: impl DecodeExt) -> broto::Result<()> {
    /// let mut messages = reader.messages::<T>();
    /// while let Some(message) = messages.next().await {
    ///     let message = message?;
    ///     // handle message
    /// }
    /// # Ok(())
    /// # }
    /// ```
    fn messages<T>(&mut self) -> std::pin::Pin<Box<dyn Stream<Item = Result<T>> + '_>>
    where
        T: Decode,
        Self: Sized,
    {
        Box::pin(futures::stream::unfold(Some(self), |state| async move {
            let reader = state?;

            let peek = match reader.fill_buf().await {
                Ok(peek) => peek,
                Err(err) => return Some((Err(err.into()), None)),
            };

            if peek.is_empty() {
                return None;
            }

            match T::decode(reader).await {
                Ok(value) => Some((Ok(value), Some(reader))),
                Err(err) => Some((Err(err), None)),
            }
        }))
    }
}

impl<R> DecodeExt for R where R: AsyncBufRead + Unpin {}

/// A collection that can be decoded once its length prefix has been read.
#[doc(hidden)]
#[allow(async_fn_in_trait)]
pub trait DecodeItems: crate::Collection + Sized {
    async fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
    where
        R: AsyncRead + Unpin;
}

impl<C, const N: usize> Encode for crate::Bounded<C, N>
where
    C: Encode + crate::Collection,
{
    async fn encode<W>(&self, writer: &mut W) -> Result<usize>
    where
        W: AsyncWrite + Unpin,
    {
        let len = crate::Collection::len(&**self);
        if len > N {
            return Err(crate::Error::LengthExceedsBound { len, max: N });
        }
        (**self).encode(writer).await
    }
}

impl<C, const N: usize> Decode for crate::Bounded<C, N>
where
    C: DecodeItems,
{
    async fn decode<R>(reader: &mut R) -> Result<Self>
    where
        R: AsyncRead + Unpin,
    {
        let len = u16::decode(reader).await? as usize;
        if len > N {
            return Err(crate::Error::LengthExceedsBound { len, max: N });
        }
        Ok(Self(C::decode_items(reader, len).await?))
    }
}

mod bool_impl {
    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Error, Result,
        r#async::{Decode, Encode},
    };

    impl Encode for bool {
        async fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            (*self as u8).encode(writer).await
        }
    }

    impl Decode for bool {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            match u8::decode(reader).await? {
                0 => Ok(false),
                1 => Ok(true),
                other => Err(Error::InvalidBool(other)),
            }
        }
    }
}

mod array {
    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Result,
        r#async::{Decode, Encode},
    };

    /// Arrays have a fixed length, so no length prefix is written.
    impl<T: Encode, const N: usize> Encode for [T; N] {
        async fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            let mut total = 0;
            for item in self {
                total += item.encode(writer).await?;
            }
            Ok(total)
        }
    }

    impl<T: Decode, const N: usize> Decode for [T; N] {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let mut items = Vec::with_capacity(N);
            for _ in 0..N {
                items.push(T::decode(reader).await?);
            }
            Ok(items
                .try_into()
                .unwrap_or_else(|_| unreachable!("exactly N items were decoded")))
        }
    }
}

mod unit {

    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Result,
        r#async::{Decode, Encode},
    };

    impl Decode for () {
        async fn decode<R>(_reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            Ok(())
        }
    }

    impl Encode for () {
        async fn encode<W>(&self, _writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            Ok(0)
        }
    }
}

mod tuple {

    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Result,
        r#async::{Decode, Encode},
    };

    impl<T> Decode for (T,)
    where
        T: Decode,
    {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let t = T::decode(reader).await?;
            Ok((t,))
        }
    }

    impl<T> Encode for (T,)
    where
        T: Encode,
    {
        async fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            let (t,) = self;
            t.encode(writer).await
        }
    }

    impl<T, U> Decode for (T, U)
    where
        T: Decode,
        U: Decode,
    {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let t = T::decode(reader).await?;
            let u = U::decode(reader).await?;
            Ok((t, u))
        }
    }

    impl<T, U> Encode for (T, U)
    where
        T: Encode,
        U: Encode,
    {
        async fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            let (t, u) = self;
            t.encode(writer).await?;
            u.encode(writer).await
        }
    }
}

mod numbers {
    macro_rules! decode {
        ($t:ty) => {
            impl Decode for $t {
                async fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: AsyncRead + Unpin,
                {
                    let mut buf = [0u8; std::mem::size_of::<$t>()];
                    reader.read_exact(&mut buf).await?;
                    Ok(<$t>::from_be_bytes(buf))
                }
            }
        };
    }

    macro_rules! encode {
        ($t:ty) => {
            impl Encode for $t {
                async fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: AsyncWrite + Unpin,
                {
                    writer.write_all(&self.to_be_bytes()).await?;
                    Ok(std::mem::size_of::<$t>())
                }
            }
        };
    }

    mod unsigned {
        use futures_io::{AsyncRead, AsyncWrite};
        use futures_util::io::{AsyncReadExt, AsyncWriteExt};

        use crate::{
            Result,
            r#async::{Decode, Encode},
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

        use futures_io::{AsyncRead, AsyncWrite};
        use futures_util::io::{AsyncReadExt, AsyncWriteExt};

        use crate::{
            Result,
            r#async::{Decode, Encode},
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
        use futures_io::{AsyncRead, AsyncWrite};
        use futures_util::io::{AsyncReadExt, AsyncWriteExt};

        use crate::{
            Result,
            r#async::{Decode, Encode},
        };

        decode!(f32);
        decode!(f64);

        encode!(f32);
        encode!(f64);
    }
}

mod string {

    use futures_io::{AsyncRead, AsyncWrite};
    use futures_util::io::{AsyncReadExt, AsyncWriteExt};

    use crate::{
        Result,
        r#async::{Decode, DecodeItems, Encode},
    };

    impl DecodeItems for String {
        async fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let mut bytes = vec![0u8; len];
            reader.read_exact(&mut bytes).await?;
            Ok(String::from_utf8_lossy(&bytes).to_string())
        }
    }

    impl Decode for String {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let len = u16::decode(reader).await? as usize;
            String::decode_items(reader, len).await
        }
    }

    impl Encode for String {
        async fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            let bytes = self.as_bytes();
            let len = (bytes.len() as u16).to_be_bytes();
            buf.write_all(&len).await?;
            buf.write_all(bytes).await?;
            Ok(2 + bytes.len())
        }
    }
}

mod options {

    use futures_io::{AsyncRead, AsyncWrite};
    use futures_util::io::{AsyncReadExt, AsyncWriteExt};

    use crate::{
        Result,
        r#async::{Decode, Encode},
    };

    impl<T> Decode for Option<T>
    where
        T: Decode,
    {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let mut buf = [0u8; 1];
            reader.read_exact(&mut buf).await?;
            if buf[0] == 0 {
                Ok(None)
            } else {
                let value = T::decode(reader).await?;
                Ok(Some(value))
            }
        }
    }

    impl<T> Encode for Option<T>
    where
        T: Encode,
    {
        async fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            match self {
                None => {
                    buf.write_all(&[0]).await?;
                    Ok(1)
                }
                Some(value) => {
                    buf.write_all(&[1]).await?;
                    value.encode(buf).await
                }
            }
        }
    }
}

mod result {

    use futures_io::{AsyncRead, AsyncWrite};
    use futures_util::io::{AsyncReadExt, AsyncWriteExt};

    use crate::{
        Result,
        r#async::{Decode, Encode},
    };

    impl<T, E> Decode for std::result::Result<T, E>
    where
        T: Decode,
        E: Decode,
    {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let mut buf = [0u8; 1];
            reader.read_exact(&mut buf).await?;
            if buf[0] == 0 {
                let value = T::decode(reader).await?;
                Ok(Ok(value))
            } else {
                let value = E::decode(reader).await?;
                Ok(Err(value))
            }
        }
    }

    impl<T, E> Encode for std::result::Result<T, E>
    where
        T: Encode,
        E: Encode,
    {
        async fn encode<W>(&self, buf: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            match self {
                Ok(value) => {
                    buf.write_all(&[0]).await?;
                    value.encode(buf).await
                }
                Err(value) => {
                    buf.write_all(&[1]).await?;
                    value.encode(buf).await
                }
            }
        }
    }
}

mod vec {

    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Result,
        r#async::{Decode, DecodeItems, Encode},
    };

    impl<T: Encode> Encode for Vec<T> {
        async fn encode<W>(&self, writer: &mut W) -> Result<usize>
        where
            W: AsyncWrite + Unpin,
        {
            let mut total = 0;
            let len =
                u16::try_from(self.len()).map_err(|_| crate::Error::LengthOverflow(self.len()))?;
            total += len.encode(writer).await?;
            for item in self {
                total += item.encode(writer).await?;
            }
            Ok(total)
        }
    }

    impl<T: Decode> DecodeItems for Vec<T> {
        async fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let mut vec = Vec::with_capacity(len);
            for _ in 0..len {
                vec.push(T::decode(reader).await?);
            }
            Ok(vec)
        }
    }

    impl<T: Decode> Decode for Vec<T> {
        async fn decode<R>(reader: &mut R) -> Result<Self>
        where
            R: AsyncRead + Unpin,
        {
            let len = u16::decode(reader).await? as usize;
            Vec::decode_items(reader, len).await
        }
    }
}

mod maps_and_sets {
    use std::{
        collections::{BTreeMap, BTreeSet, HashMap, HashSet},
        hash::{BuildHasher, Hash},
    };

    use futures_io::{AsyncRead, AsyncWrite};

    use crate::{
        Result,
        r#async::{Decode, DecodeItems, Encode},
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
                async fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: AsyncWrite + Unpin,
                {
                    let mut total = prefix(self.len())?.encode(writer).await?;
                    for (key, value) in self {
                        total += key.encode(writer).await?;
                        total += value.encode(writer).await?;
                    }
                    Ok(total)
                }
            }

            impl<$($g)*> DecodeItems for $t
            where
                K: Decode $($b)*,
                V: Decode,
            {
                async fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
                where
                    R: AsyncRead + Unpin,
                {
                    let mut map = <$t>::default();
                    for _ in 0..len {
                        let key = K::decode(reader).await?;
                        let value = V::decode(reader).await?;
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
                async fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: AsyncRead + Unpin,
                {
                    let len = u16::decode(reader).await? as usize;
                    <$t>::decode_items(reader, len).await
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
                async fn encode<W>(&self, writer: &mut W) -> Result<usize>
                where
                    W: AsyncWrite + Unpin,
                {
                    let mut total = prefix(self.len())?.encode(writer).await?;
                    for item in self {
                        total += item.encode(writer).await?;
                    }
                    Ok(total)
                }
            }

            impl<$($g)*> DecodeItems for $t
            where
                T: Decode $($b)*,
            {
                async fn decode_items<R>(reader: &mut R, len: usize) -> Result<Self>
                where
                    R: AsyncRead + Unpin,
                {
                    let mut set = <$t>::default();
                    for _ in 0..len {
                        set.insert(T::decode(reader).await?);
                    }
                    Ok(set)
                }
            }

            impl<$($g)*> Decode for $t
            where
                T: Decode $($b)*,
            {
                async fn decode<R>(reader: &mut R) -> Result<Self>
                where
                    R: AsyncRead + Unpin,
                {
                    let len = u16::decode(reader).await? as usize;
                    <$t>::decode_items(reader, len).await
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
    use futures::{executor::block_on, io::Cursor};

    use super::{Decode, Encode};
    use crate::{Bounded, Error};
    use std::collections::BTreeMap;

    const MAX: usize = 2;

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Packet {
        flag: bool,
        items: Bounded<Vec<u8>, MAX>,
    }

    #[test]
    fn bool_roundtrip() {
        block_on(async {
            let mut buf = Vec::new();
            true.encode(&mut buf).await.unwrap();
            false.encode(&mut buf).await.unwrap();
            assert_eq!(buf, [1, 0]);
            let mut r = Cursor::new(buf);
            assert!(bool::decode(&mut r).await.unwrap());
            assert!(!bool::decode(&mut r).await.unwrap());
        });
    }

    #[test]
    fn bool_invalid_byte() {
        block_on(async {
            assert!(matches!(
                bool::decode(&mut Cursor::new(vec![2u8])).await,
                Err(Error::InvalidBool(2))
            ));
        });
    }

    #[test]
    fn bounded_within_roundtrips_with_unchanged_wire_format() {
        block_on(async {
            let msg = Packet {
                flag: true,
                items: vec![1, 2].try_into().unwrap(),
            };
            let mut buf = Vec::new();
            msg.encode(&mut buf).await.unwrap();
            assert_eq!(buf, [1, 0, 2, 1, 2]);
            assert_eq!(Packet::decode(&mut Cursor::new(buf)).await.unwrap(), msg);
        });
    }

    #[test]
    fn bounded_encode_over_fails() {
        block_on(async {
            let over = Bounded::<Vec<u8>, 2>(vec![1, 2, 3]);
            assert!(matches!(
                over.encode(&mut Vec::new()).await,
                Err(Error::LengthExceedsBound { len: 3, max: 2 })
            ));
        });
    }

    #[test]
    fn bounded_decode_over_fails() {
        block_on(async {
            assert!(matches!(
                Packet::decode(&mut Cursor::new(vec![0u8, 0, 3])).await,
                Err(Error::LengthExceedsBound { len: 3, max: 2 })
            ));
            assert!(matches!(
                Option::<Bounded<String, 1>>::decode(&mut Cursor::new(vec![1u8, 0, 2])).await,
                Err(Error::LengthExceedsBound { len: 2, max: 1 })
            ));
        });
    }

    #[test]
    fn map_roundtrip() {
        block_on(async {
            let m: Bounded<BTreeMap<u8, u8>, 1> = BTreeMap::from([(1, 2)]).try_into().unwrap();
            let mut buf = Vec::new();
            m.encode(&mut buf).await.unwrap();
            assert_eq!(buf, [0, 1, 1, 2]);
            let back = Bounded::<BTreeMap<u8, u8>, 1>::decode(&mut Cursor::new(buf)).await;
            assert_eq!(back.unwrap(), m);
        });
    }

    #[test]
    fn array_roundtrip_without_length_prefix() {
        block_on(async {
            let arr = [true, false, true];
            let mut buf = Vec::new();
            assert_eq!(arr.encode(&mut buf).await.unwrap(), 3);
            assert_eq!(buf, [1, 0, 1]);
            assert_eq!(
                <[bool; 3]>::decode(&mut Cursor::new(buf)).await.unwrap(),
                arr
            );
        });
    }

    #[test]
    fn array_truncated_input_errors() {
        block_on(async {
            assert!(
                <[u32; 2]>::decode(&mut Cursor::new(vec![0u8; 7]))
                    .await
                    .is_err()
            );
        });
    }
}
