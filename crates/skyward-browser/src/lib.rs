   //! Browser runtime, communication protocol and Android sandbox.

   pub mod protocol;
   pub mod runtime;
   #[cfg(target_os = "android")]
   pub mod sandbox;
