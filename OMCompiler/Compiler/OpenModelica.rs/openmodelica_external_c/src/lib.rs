//! External `"C"` and `"FORTRAN 77"` functions of a model: their signatures, and
//! the C wrappers and builds of their `Include` and `Library` code. Shared by the
//! code generator and the hosts that call them.

mod host_build;
mod sig;

pub use host_build::*;
pub use sig::*;
