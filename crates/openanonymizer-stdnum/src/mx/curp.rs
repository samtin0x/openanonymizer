// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.mx.curp`: the Mexican personal identifier (CURP).

use crate::prelude::*;

const BLACKLIST: &[&str] = &[
    "BACA", "BAKA", "BUEI", "BUEY", "CACA", "CACO", "CAGA", "CAGO", "CAKA", "CAKO", "COGE", "COGI", "COJA", "COJE",
    "COJI", "COJO", "COLA", "CULO", "FALO", "FETO", "GETA", "GUEI", "GUEY", "JETA", "JOTO", "KACA", "KACO", "KAGA",
    "KAGO", "KAKA", "KAKO", "KOGE", "KOGI", "KOJA", "KOJE", "KOJI", "KOJO", "KOLA", "KULO", "LILO", "LOCA", "LOCO",
    "LOKA", "LOKO", "MAME", "MAMO", "MEAR", "MEAS", "MEON", "MIAR", "MION", "MOCO", "MOKO", "MULA", "MULO", "NACA",
    "NACO", "PEDA", "PEDO", "PENE", "PIPI", "PITO", "POPO", "PUTA", "PUTO", "QULO", "RATA", "ROBA", "ROBE", "ROBO",
    "RUIN", "SENO", "TETA", "VACA", "VAGA", "VAGO", "VAKA", "VUEI", "VUEY", "WUEI", "WUEY",
];

const STATES: &[&str] = &[
    "AS", "BC", "BS", "CC", "CH", "CL", "CM", "CS", "DF", "DG", "GR", "GT", "HG", "JC", "MC", "MN", "MS", "NE", "NL",
    "NT", "OC", "PL", "QR", "QT", "SL", "SP", "SR", "TC", "TL", "TS", "VZ", "YN", "ZS",
];

const ALPHA: &str = "0123456789ABCDEFGHIJKLMN&OPQRSTUVWXYZ";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "-_ ")));
    ensure(number.len() == 18)?;
    let cls = |c: char, k: u8| match k {
        b'A' => c.is_ascii_uppercase(),
        b'9' => c.is_ascii_digit(),
        _ => c.is_ascii_uppercase() || c.is_ascii_digit(),
    };
    let pat = b"AAAA999999AAAAAAX9";
    ensure(number.iter().zip(pat.iter()).all(|(&c, &k)| cls(c, k)))?;
    ensure_component(!BLACKLIST.contains(&number[..4].text().as_str()))?;
    let mut year = number.span(4, 6).parse_i64()?;
    let month = number.span(6, 8).parse_i64()?;
    let day = number.span(8, 10).parse_i64()?;
    year += if is_digit(number[16]) { 1900 } else { 2000 };
    calendar_date(year, month, day)?;
    ensure_component(number[10] == 'H' || number[10] == 'M')?;
    ensure_component(STATES.contains(&number[11..13].text().as_str()))?;
    let mut check = 0i64;
    for (i, &c) in (0i64..).zip(number[..17].iter()) {
        check += index_in(ALPHA, c)? * (18 - i);
    }
    ensure(is_digit_of(number[17], (10 - check % 10) % 10))
}
