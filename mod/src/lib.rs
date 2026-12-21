//! Real Car Names — PengVIn native mod (ABI v1) that hands its `scripts/`
//! folder to VISE. All the work is in `scripts/real_car_names.luau`.

use pengvin_mod::declare_mod;
use vise_bridge::{GenericViseMod, ViseBridgeSpec};

struct RealCarNamesSpec;

impl ViseBridgeSpec for RealCarNamesSpec {
    const NAME: &'static str = "real-car-names";
}

declare_mod!(GenericViseMod<RealCarNamesSpec>);
