//! Ordinals for scalar structured values whose full domain cannot fit in bits.
//! Zero denotes absence. Every other code is one plus its domain ordinal. A
//! domain with more values than a code tells apart has no codes at all: its
//! values are held by their parts, and none is stored (#462).
use crate::compile::Integers;
use idealis_semantics::reference::Data;
use std::sync::Arc;

pub(crate) enum Field {
    Bits(Vec<u64>),
    Indexed(Arc<Layout>),
}

impl Field {
    pub(crate) fn integers(&self) -> Option<Integers> {
        match self {
            Self::Bits(_) => None,
            Self::Indexed(layout) => layout.integers(),
        }
    }

    /// The number of values, where each has a code.
    pub(crate) fn count(&self) -> Option<usize> {
        match self {
            Self::Bits(bits) => Some(bits.len()),
            Self::Indexed(layout) => layout.count,
        }
    }

    /// `count` of a part of values that have codes.
    fn size(&self) -> usize {
        self.count().expect("a part whose values have codes")
    }

    fn ordinal(&self, code: u64) -> Option<usize> {
        match self {
            Self::Bits(bits) => bits.iter().position(|&bit| bit == code),
            Self::Indexed(layout) => {
                let ordinal = usize::try_from(code.checked_sub(1)?).ok()?;
                (ordinal < layout.count?).then_some(ordinal)
            }
        }
    }

    fn code(&self, ordinal: usize) -> u64 {
        match self {
            Self::Bits(bits) => bits[ordinal],
            Self::Indexed(_) => ordinal as u64 + 1,
        }
    }

    pub(crate) fn bit_mask(&self) -> Option<u64> {
        match self {
            Self::Bits(bits) => Some(bits.iter().fold(0, |mask, bit| mask | bit)),
            Self::Indexed(_) => None,
        }
    }

    fn decode(&self, ordinal: usize, atoms: &[Data]) -> Data {
        match self {
            Self::Bits(bits) => atoms[bits[ordinal].trailing_zeros() as usize].clone(),
            Self::Indexed(layout) => layout.decode(ordinal, atoms),
        }
    }
}

pub(crate) struct Layout {
    /// The number of values, and none where they have no codes.
    count: Option<usize>,
    kind: Kind,
}

enum Kind {
    Sequence {
        element: Field,
        max: usize,
        /// Offset of each length, plus the total as a sentinel, where the
        /// values have codes.
        offsets: Vec<usize>,
    },
    Record {
        name: String,
        fields: Vec<(String, Field)>,
    },
    /// The integers of a sort, which have no atoms (#450).
    Integers(Integers),
    /// The values of a variant that is stored nowhere (#502), without codes.
    Variant,
}

pub(crate) struct Projection {
    layout: Arc<Layout>,
    field: usize,
    stride: usize,
}

impl Projection {
    pub(crate) fn evaluate(&self, code: u64) -> u64 {
        let Some(rank) = code.checked_sub(1) else {
            return 0;
        };
        let Kind::Record { fields, .. } = &self.layout.kind else {
            unreachable!("projection of a record")
        };
        let domain = &fields[self.field].1;
        domain.code((rank as usize / self.stride) % domain.size())
    }
}

impl Layout {
    pub(crate) fn project(self: &Arc<Self>, name: &str) -> Option<(Projection, Option<u64>)> {
        let Kind::Record { fields, .. } = &self.kind else {
            return None;
        };
        let field = fields.iter().position(|(key, _)| key == name)?;
        // A record domain that is empty or has no codes has no nonzero code,
        // so its stride is unused.
        let stride = match self.count {
            None | Some(0) => 1,
            Some(_) => fields[field + 1..]
                .iter()
                .map(|(_, domain)| domain.size())
                .product(),
        };
        Some((
            Projection {
                layout: Arc::clone(self),
                field,
                stride,
            },
            fields[field].1.bit_mask(),
        ))
    }

    pub(crate) fn record_field(&self, code: u64, index: usize) -> u64 {
        let Kind::Record { fields, .. } = &self.kind else {
            unreachable!("a record layout")
        };
        let stride: usize = fields[index + 1..]
            .iter()
            .map(|(_, field)| field.size())
            .product();
        let domain = &fields[index].1;
        domain.code(((code - 1) as usize / stride) % domain.size())
    }

    pub(crate) fn sequence_element(&self) -> Option<(&Field, usize)> {
        match &self.kind {
            Kind::Sequence { element, max, .. } => Some((element, *max)),
            Kind::Record { .. } | Kind::Integers(_) | Kind::Variant => None,
        }
    }

    pub(crate) fn numbered(integers: Integers) -> Self {
        Self {
            count: Some(integers.values().count()),
            kind: Kind::Integers(integers),
        }
    }

    pub(crate) fn variant() -> Self {
        Self {
            count: None,
            kind: Kind::Variant,
        }
    }

    /// The coding of the integers that the codes stand for.
    pub(crate) fn integers(&self) -> Option<Integers> {
        match self.kind {
            Kind::Integers(integers) => Some(integers),
            _ => None,
        }
    }

    fn sequence_digits(&self, ordinal: usize) -> (&Field, impl Iterator<Item = usize>) {
        let Kind::Sequence {
            element, offsets, ..
        } = &self.kind
        else {
            unreachable!("sequence layout")
        };
        let len = offsets.partition_point(|&offset| offset <= ordinal) - 1;
        let mut rank = ordinal - offsets[len];
        let digits = (0..len).map(move |_| {
            let digit = rank % element.size();
            rank /= element.size();
            digit
        });
        (element, digits)
    }

    pub(crate) fn sequence_codes(&self, code: u64) -> Vec<u64> {
        self.sequence_items(code, |code| code)
    }

    pub(crate) fn sequence_items<T>(&self, code: u64, item: impl Fn(u64) -> T) -> Vec<T> {
        let (element, digits) = self.sequence_digits((code - 1) as usize);
        let mut items: Vec<_> = digits.map(|ordinal| item(element.code(ordinal))).collect();
        items.reverse();
        items
    }

    /// The number of values, where each has a code.
    pub(crate) fn count(&self) -> Option<usize> {
        self.count
    }

    pub(crate) fn sequence(element: Field, max: usize) -> Self {
        let offsets = element.count().and_then(|size| lengths(size, max));
        Self {
            count: offsets.as_ref().and_then(|offsets| offsets.last().copied()),
            kind: Kind::Sequence {
                element,
                max,
                offsets: offsets.unwrap_or_default(),
            },
        }
    }

    pub(crate) fn record(name: String, fields: Vec<(String, Field)>) -> Self {
        let mut sizes = fields.iter().map(|(_, domain)| domain.count());
        Self {
            count: (sizes.try_fold(1usize, |count, size| count.checked_mul(size?)))
                .filter(|&count| count < usize::MAX),
            kind: Kind::Record { name, fields },
        }
    }

    pub(crate) fn encode(&self, values: impl ExactSizeIterator<Item = Option<u64>>) -> Option<u64> {
        let count = self.count?;
        let rank = match &self.kind {
            Kind::Sequence {
                element, offsets, ..
            } => {
                let len = values.len();
                if len >= offsets.len() - 1 {
                    return None;
                }
                let within = values.into_iter().try_fold(0, |rank, code| {
                    Some(rank * element.size() + element.ordinal(code?)?)
                })?;
                offsets[len] + within
            }
            Kind::Record { fields, .. } => {
                if values.len() != fields.len() {
                    return None;
                }
                values
                    .zip(fields)
                    .try_fold(0, |rank, (code, (_, domain))| {
                        Some(rank * domain.size() + domain.ordinal(code?)?)
                    })?
            }
            Kind::Integers(_) => unreachable!("an integer has no parts"),
            Kind::Variant => unreachable!("a variant with a code has an atom"),
        };
        (rank < count).then_some(rank as u64 + 1)
    }

    pub(crate) fn decode(&self, ordinal: usize, atoms: &[Data]) -> Data {
        match &self.kind {
            Kind::Sequence { .. } => {
                let (element, digits) = self.sequence_digits(ordinal);
                let mut items: Vec<_> = digits
                    .map(|ordinal| element.decode(ordinal, atoms))
                    .collect();
                items.reverse();
                Data::Sequence(items)
            }
            Kind::Record { name, fields } => {
                let mut rank = ordinal;
                let mut values: Vec<_> = fields
                    .iter()
                    .rev()
                    .map(|(name, domain)| {
                        let value = domain.decode(rank % domain.size(), atoms);
                        rank /= domain.size();
                        (name.clone(), value)
                    })
                    .collect();
                values.reverse();
                Data::Record(name.clone(), values)
            }
            Kind::Integers(integers) => Data::Int(integers.decode(ordinal as u64 + 1)),
            Kind::Variant => unreachable!("a variant with a code has an atom"),
        }
    }
}

/// The offset of each length up to `max` among the sequences of elements with
/// `size` values, and their number. None where a code does not reach them all.
fn lengths(size: usize, max: usize) -> Option<Vec<usize>> {
    let mut offsets = vec![0usize];
    let mut block = 1usize;
    for length in 0..=max {
        offsets.push(offsets.last()?.checked_add(block)?);
        if length < max {
            block = block.checked_mul(size)?;
        }
    }
    offsets.last()?.checked_add(1)?;
    Some(offsets)
}
