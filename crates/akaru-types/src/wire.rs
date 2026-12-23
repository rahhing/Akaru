#[macro_export]
macro_rules! stable_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$variant_meta:meta])* $variant:ident = $tag:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $( $(#[$variant_meta])* $variant ),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[ $( Self::$variant ),+ ];

            pub const fn tag(self) -> &'static str {
                match self { $( Self::$variant => $tag ),+ }
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.tag())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let tag = <String as serde::Deserialize>::deserialize(deserializer)?;

                match tag.as_str() {
                    $( $tag => Ok(Self::$variant), )+
                    _ => Err(serde::de::Error::unknown_variant(&tag, &[$($tag),+])),
                }
            }
        }
    };
}

#[macro_export]
macro_rules! tagged_serde {
    ($name:ident, $(
        $tag:literal => $variant:ident
        $( ( $($tuple:ident),+ ) )?
        $( { $($field:ident),+ } )?
    ),+ $(,)?) => {
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $( Self::$variant $( ($($tuple),+) )? $( {$($field),+} )? =>
                        serde::Serialize::serialize(&($tag, ($($($tuple,)+)? $($($field,)+)?)), serializer), )+
                }
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct TaggedVisitor;

                impl<'de> serde::de::Visitor<'de> for TaggedVisitor {
                    type Value = $name;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        formatter.write_str("a variant tag and its payload")
                    }

                    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                        let tag: String = seq.next_element()?.ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;

                        match tag.as_str() {
                            $( $tag => {
                                let ($($($tuple,)+)? $($($field,)+)?) = seq.next_element()?.ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                                Ok($name::$variant $( ($($tuple),+) )? $( {$($field),+} )?)
                            }, )+
                            _ => Err(serde::de::Error::unknown_variant(&tag, &[$($tag),+])),
                        }
                    }
                }

                deserializer.deserialize_tuple(2, TaggedVisitor)
            }
        }
    };
}
