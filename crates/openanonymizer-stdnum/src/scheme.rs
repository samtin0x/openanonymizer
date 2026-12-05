//! The schemes by name: [`Scheme`] names each python-stdnum module this crate validates.
use crate::chars::{to_chars, Result};
use crate::{ar, at, th, tr, tw, ua, us, vn, Date, FALLBACK_TODAY};
use crate::{
    be, bg, br, ca, ch, checksum, cl, cn, cy, cz, de, dk, do_, ec, ee, es, eu, fi, fr, gb, gr, hr, hu, iban, id,
};
use crate::{ie, il, in_, lu, mt};
use crate::{is, it, jp, kr, li, lt, lv, me, mx, my, mz, nl, no, nz, pe, pk, pl, pt, py, ro, rs, ru, se, si, sk};
use std::fmt;
use std::str::FromStr;

macro_rules! schemes {
    ($($variant:ident => $name:literal,)*) => {
        /// A validation scheme: one python-stdnum module. `iban_nocountry` (an IBAN without its national check)
        /// and `mx.rfc_checkdigits` (an RFC with its check digits) are variants of `stdnum.iban` and
        /// `stdnum.mx.rfc`; `sk.rc` and `ec.ci` are python-stdnum's own aliases.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[non_exhaustive]
        pub enum Scheme {
            $(
                #[doc = concat!("`", $name, "`")]
                $variant,
            )*
        }

        impl Scheme {
            /// Every scheme.
            pub const ALL: &'static [Scheme] = &[$(Scheme::$variant,)*];

            /// The python-stdnum name of the scheme, e.g. `es.dni`.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Scheme::$variant => $name,)*
                }
            }
        }

        /// Every scheme name, in the order of [`Scheme::ALL`] (checked against [`Scheme::name`]).
        #[cfg(test)]
        const NAMES: &[&str] = &[$($name,)*];

        /// Parses a python-stdnum name (`es.dni`), the way the fixtures and the rule files name schemes.
        impl FromStr for Scheme {
            type Err = UnknownScheme;

            fn from_str(s: &str) -> Result<Scheme, UnknownScheme> {
                match s {
                    $($name => Ok(Scheme::$variant),)*
                    _ => Err(UnknownScheme),
                }
            }
        }
    };
}

schemes! {
    Iban => "iban",
    IbanNoCountry => "iban_nocountry",
    Luhn => "luhn",
    Ean => "ean",
    ArCuit => "ar.cuit",
    ClRut => "cl.rut",
    EsCif => "es.cif",
    EsDni => "es.dni",
    EsNie => "es.nie",
    EsNif => "es.nif",
    GbNhs => "gb.nhs",
    MxCurp => "mx.curp",
    MxRfcCheckDigits => "mx.rfc_checkdigits",
    AtVnr => "at.vnr",
    BeNn => "be.nn",
    BgEgn => "bg.egn",
    BrCnpj => "br.cnpj",
    BrCpf => "br.cpf",
    CaSin => "ca.sin",
    ChSsn => "ch.ssn",
    ChUid => "ch.uid",
    CnRic => "cn.ric",
    CnUscc => "cn.uscc",
    CzRc => "cz.rc",
    DeIdnr => "de.idnr",
    EeIk => "ee.ik",
    FiHetu => "fi.hetu",
    FiYtunnus => "fi.ytunnus",
    FrNir => "fr.nir",
    FrSiren => "fr.siren",
    FrSiret => "fr.siret",
    GrAmka => "gr.amka",
    IePps => "ie.pps",
    IlIdnr => "il.idnr",
    InAadhaar => "in_.aadhaar",
    InPan => "in_.pan",
    ItCodicefiscale => "it.codicefiscale",
    ItIva => "it.iva",
    JpCn => "jp.cn",
    KrBrn => "kr.brn",
    KrRrn => "kr.rrn",
    LvPvn => "lv.pvn",
    NlBsn => "nl.bsn",
    NoFodselsnummer => "no.fodselsnummer",
    NoOrgnr => "no.orgnr",
    PlNip => "pl.nip",
    PlPesel => "pl.pesel",
    PtCc => "pt.cc",
    PtNif => "pt.nif",
    RoCnp => "ro.cnp",
    RuInn => "ru.inn",
    SePersonnummer => "se.personnummer",
    SiEmso => "si.emso",
    ThPin => "th.pin",
    TrTckimlik => "tr.tckimlik",
    TwUbn => "tw.ubn",
    PlRegon => "pl.regon",
    HrOib => "hr.oib",
    RsPib => "rs.pib",
    MePib => "me.pib",
    RoCui => "ro.cui",
    GrVat => "gr.vat",
    BgPnf => "bg.pnf",
    BgVat => "bg.vat",
    CzDic => "cz.dic",
    SkDph => "sk.dph",
    UaRntrc => "ua.rntrc",
    BeBis => "be.bis",
    BeSsn => "be.ssn",
    IsKennitala => "is_.kennitala",
    LiPeid => "li.peid",
    LtAsmens => "lt.asmens",
    TrVkn => "tr.vkn",
    IdNik => "id.nik",
    PkCnic => "pk.cnic",
    MyNric => "my.nric",
    VnMst => "vn.mst",
    NzIrd => "nz.ird",
    CaBcPhn => "ca.bc_phn",
    UsAtin => "us.atin",
    EcRuc => "ec.ruc",
    PeRuc => "pe.ruc",
    PyRuc => "py.ruc",
    DoRnc => "do.rnc",
    DoCedula => "do.cedula",
    InVid => "in_.vid",
    MzNuit => "mz.nuit",
    SkRc => "sk.rc",
    EcCi => "ec.ci",
    EuVat => "eu.vat",
    EuOss => "eu.oss",
    DkCvr => "dk.cvr",
    GbVat => "gb.vat",
    UsEin => "us.ein",
    EeRegistrikood => "ee.registrikood",
    EeKmkr => "ee.kmkr",
    HuAnum => "hu.anum",
    UaEdrpou => "ua.edrpou",
    FiAlv => "fi.alv",
    IlHp => "il.hp",
    NlBtw => "nl.btw",
    AtUid => "at.uid",
    AtBusinessid => "at.businessid",
    DeVat => "de.vat",
    FrTva => "fr.tva",
    NoMva => "no.mva",
    SeOrgnr => "se.orgnr",
    SeVat => "se.vat",
    RoOnrc => "ro.onrc",
    RoCf => "ro.cf",
    SiDdv => "si.ddv",
    SiMaticna => "si.maticna",
    LtPvm => "lt.pvm",
    IsVsk => "is_.vsk",
    InGstin => "in_.gstin",
    ThTin => "th.tin",
    ThMoa => "th.moa",
    BeVat => "be.vat",
    IeVat => "ie.vat",
    CyVat => "cy.vat",
    LuTva => "lu.tva",
    MtVat => "mt.vat",
}

/// The error of parsing a name that is not one of the [`Scheme`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownScheme;

impl fmt::Display for UnknownScheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown stdnum scheme")
    }
}

impl std::error::Error for UnknownScheme {}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Scheme {
    /// `stdnum.<scheme>.is_valid(s)`. A [date-dependent](Scheme::is_date_dependent) scheme uses
    /// [`FALLBACK_TODAY`]; [`Scheme::is_valid_on`] gives python-stdnum's answer on a given day.
    #[must_use]
    pub fn is_valid(self, s: &str) -> bool {
        self.is_valid_on(s, FALLBACK_TODAY)
    }

    /// `stdnum.<scheme>.is_valid(s)` as python-stdnum would answer on `today`.
    #[must_use]
    pub fn is_valid_on(self, s: &str, today: Date) -> bool {
        self.validate(&to_chars(s), today).is_ok()
    }

    #[allow(clippy::too_many_lines, reason = "one arm per scheme: a flat dispatch table reads best in one place")]
    fn validate(self, v: &[char], today: Date) -> Result<()> {
        match self {
            Scheme::Iban => iban::validate(v, true).map(|_| ()),
            Scheme::IbanNoCountry => iban::validate(v, false).map(|_| ()),
            Scheme::Luhn => checksum::luhn::validate(v).map(|_| ()),
            Scheme::Ean => checksum::ean::validate(v).map(|_| ()),
            Scheme::ArCuit => ar::cuit::validate(v),
            Scheme::ClRut => cl::rut::validate(v),
            Scheme::EsCif => es::cif::validate(v),
            Scheme::EsDni => es::dni::validate(v),
            Scheme::EsNie => es::nie::validate(v),
            Scheme::EsNif => es::nif::validate(v),
            Scheme::GbNhs => gb::nhs::validate(v),
            Scheme::MxCurp => mx::curp::validate(v),
            Scheme::MxRfcCheckDigits => mx::rfc::validate(v),
            Scheme::AtVnr => at::vnr::validate(v),
            Scheme::BeNn => be::nn::validate(v, today),
            Scheme::BgEgn => bg::egn::validate(v),
            Scheme::BrCnpj => br::cnpj::validate(v),
            Scheme::BrCpf => br::cpf::validate(v),
            Scheme::CaSin => ca::sin::validate(v),
            Scheme::ChSsn => ch::ssn::validate(v),
            Scheme::ChUid => ch::uid::validate(v),
            Scheme::CnRic => cn::ric::validate(v),
            Scheme::CnUscc => cn::uscc::validate(v),
            Scheme::CzRc | Scheme::SkRc => cz::rc::validate(v),
            Scheme::DeIdnr => de::idnr::validate(v),
            Scheme::EeIk => ee::ik::validate(v),
            Scheme::FiHetu => fi::hetu::validate(v),
            Scheme::FiYtunnus => fi::ytunnus::validate(v),
            Scheme::FrNir => fr::nir::validate(v),
            Scheme::FrSiren => fr::siren::validate(v),
            Scheme::FrSiret => fr::siret::validate(v),
            Scheme::GrAmka => gr::amka::validate(v),
            Scheme::IePps => ie::pps::validate(v),
            Scheme::IlIdnr => il::idnr::validate(v),
            Scheme::InAadhaar => in_::aadhaar::validate(v),
            Scheme::InPan => in_::pan::validate(v),
            Scheme::ItCodicefiscale => it::codicefiscale::validate(v),
            Scheme::ItIva => it::iva::validate(v),
            Scheme::JpCn => jp::cn::validate(v),
            Scheme::KrBrn => kr::brn::validate(v),
            Scheme::KrRrn => kr::rrn::validate(v),
            Scheme::LvPvn => lv::pvn::validate(v),
            Scheme::NlBsn => nl::bsn::validate(v),
            Scheme::NoFodselsnummer => no::fodselsnummer::validate(v, today),
            Scheme::NoOrgnr => no::orgnr::validate(v),
            Scheme::PlNip => pl::nip::validate(v),
            Scheme::PlPesel => pl::pesel::validate(v),
            Scheme::PtCc => pt::cc::validate(v),
            Scheme::PtNif => pt::nif::validate(v),
            Scheme::RoCnp => ro::cnp::validate(v),
            Scheme::RuInn => ru::inn::validate(v),
            Scheme::SePersonnummer => se::personnummer::validate(v, today),
            Scheme::SiEmso => si::emso::validate(v),
            Scheme::ThPin => th::pin::validate(v),
            Scheme::TrTckimlik => tr::tckimlik::validate(v),
            Scheme::TwUbn => tw::ubn::validate(v),
            Scheme::PlRegon => pl::regon::validate(v),
            Scheme::HrOib => hr::oib::validate(v),
            Scheme::RsPib => rs::pib::validate(v),
            Scheme::MePib => me::pib::validate(v),
            Scheme::RoCui => ro::cui::validate(v),
            Scheme::GrVat => gr::vat::validate(v),
            Scheme::BgPnf => bg::pnf::validate(v),
            Scheme::BgVat => bg::vat::validate(v),
            Scheme::CzDic => cz::dic::validate(v),
            Scheme::SkDph => sk::dph::validate(v),
            Scheme::UaRntrc => ua::rntrc::validate(v),
            Scheme::BeBis => be::bis::validate(v, today),
            Scheme::BeSsn => be::ssn::validate(v, today),
            Scheme::IsKennitala => is::kennitala::validate(v),
            Scheme::LiPeid => li::peid::validate(v),
            Scheme::LtAsmens => lt::asmens::validate(v),
            Scheme::TrVkn => tr::vkn::validate(v),
            Scheme::IdNik => id::nik::validate(v),
            Scheme::PkCnic => pk::cnic::validate(v),
            Scheme::MyNric => my::nric::validate(v),
            Scheme::VnMst => vn::mst::validate(v),
            Scheme::NzIrd => nz::ird::validate(v),
            Scheme::CaBcPhn => ca::bc_phn::validate(v),
            Scheme::UsAtin => us::atin::validate(v),
            Scheme::EcRuc => ec::ruc::validate(v),
            Scheme::PeRuc => pe::ruc::validate(v),
            Scheme::PyRuc => py::ruc::validate(v),
            Scheme::DoRnc => do_::rnc::validate(v),
            Scheme::DoCedula => do_::cedula::validate(v),
            Scheme::InVid => in_::vid::validate(v),
            Scheme::MzNuit => mz::nuit::validate(v),
            Scheme::EcCi => ec::ci::validate(v),
            Scheme::EuVat => eu::vat::validate(v),
            Scheme::EuOss => eu::oss::validate(v),
            Scheme::DkCvr => dk::cvr::validate(v),
            Scheme::GbVat => gb::vat::validate(v),
            Scheme::UsEin => us::ein::validate(v),
            Scheme::EeRegistrikood => ee::registrikood::validate(v),
            Scheme::EeKmkr => ee::kmkr::validate(v),
            Scheme::HuAnum => hu::anum::validate(v),
            Scheme::UaEdrpou => ua::edrpou::validate(v),
            Scheme::FiAlv => fi::alv::validate(v),
            Scheme::IlHp => il::hp::validate(v),
            Scheme::NlBtw => nl::btw::validate(v),
            Scheme::AtUid => at::uid::validate(v),
            Scheme::AtBusinessid => at::businessid::validate(v),
            Scheme::DeVat => de::vat::validate(v),
            Scheme::FrTva => fr::tva::validate(v),
            Scheme::NoMva => no::mva::validate(v),
            Scheme::SeOrgnr => se::orgnr::validate(v),
            Scheme::SeVat => se::vat::validate(v),
            Scheme::RoOnrc => ro::onrc::validate(v, today),
            Scheme::RoCf => ro::cf::validate(v),
            Scheme::SiDdv => si::ddv::validate(v),
            Scheme::SiMaticna => si::maticna::validate(v),
            Scheme::LtPvm => lt::pvm::validate(v),
            Scheme::IsVsk => is::vsk::validate(v),
            Scheme::InGstin => in_::gstin::validate(v),
            Scheme::ThTin => th::tin::validate(v),
            Scheme::ThMoa => th::moa::validate(v),
            Scheme::BeVat => be::vat::validate(v),
            Scheme::IeVat => ie::vat::validate(v),
            Scheme::CyVat => cy::vat::validate(v),
            Scheme::LuTva => lu::tva::validate(v),
            Scheme::MtVat => mt::vat::validate(v),
        }
    }

    /// Whether python-stdnum 2.2's verdict reads the current date:
    /// - be.nn, be.bis, be.ssn: a 20xx birth year is tried only when `yy + 2000 <= today.year`;
    /// - no.fodselsnummer: a birth date after today is invalid;
    /// - se.personnummer: the century of a 10-digit number is inferred from today's year;
    /// - ro.onrc: a registration year after the current one is invalid.
    ///
    /// (The birth date of be.nn depends on it too.)
    #[must_use]
    pub fn is_date_dependent(self) -> bool {
        matches!(
            self,
            Scheme::BeNn
                | Scheme::BeBis
                | Scheme::BeSsn
                | Scheme::NoFodselsnummer
                | Scheme::SePersonnummer
                | Scheme::RoOnrc
        )
    }

    /// Whether the scheme has a `get_birth_date`: pl.pesel, ee.ik, be.nn, ro.cnp and si.emso.
    #[must_use]
    pub fn has_birth_date(self) -> bool {
        matches!(self, Scheme::PlPesel | Scheme::EeIk | Scheme::BeNn | Scheme::RoCnp | Scheme::SiEmso)
    }

    /// `stdnum.<scheme>.get_birth_date(s)` on `today` (only be.nn reads the date): None where python-stdnum fails
    /// or has no date, and for a scheme without a birth date.
    #[must_use]
    pub fn birth_date_on(self, s: &str, today: Date) -> Option<Date> {
        let v = to_chars(s);
        match self {
            Scheme::PlPesel => pl::pesel::birth_date(&v).ok(),
            Scheme::EeIk => ee::ik::birth_date(&v).ok(),
            Scheme::BeNn => be::nn::birth_date(&v, today).ok().flatten(),
            Scheme::RoCnp => ro::cnp::birth_date(&v).ok(),
            Scheme::SiEmso => si::emso::birth_date(&v).ok(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_parses_back_to_its_scheme() {
        assert_eq!(Scheme::ALL.len(), NAMES.len());
        for (&s, &name) in Scheme::ALL.iter().zip(NAMES) {
            assert_eq!(s.name(), name);
            assert_eq!(name.parse::<Scheme>(), Ok(s));
            assert_eq!(s.to_string(), name);
        }
    }

    #[test]
    fn unknown_names_do_not_parse() {
        for name in ["", "es", "es.dni ", "ES.DNI", "xx.unknown"] {
            assert_eq!(name.parse::<Scheme>(), Err(UnknownScheme), "{name:?}");
        }
    }

    #[test]
    fn date_and_birth_date_flags_name_the_documented_schemes() {
        let names =
            |f: fn(Scheme) -> bool| -> Vec<&str> { Scheme::ALL.iter().filter(|s| f(**s)).map(|s| s.name()).collect() };
        let mut dated = names(Scheme::is_date_dependent);
        dated.sort_unstable();
        assert_eq!(dated, ["be.bis", "be.nn", "be.ssn", "no.fodselsnummer", "ro.onrc", "se.personnummer"]);
        let mut born = names(Scheme::has_birth_date);
        born.sort_unstable();
        assert_eq!(born, ["be.nn", "ee.ik", "pl.pesel", "ro.cnp", "si.emso"]);
    }
}
