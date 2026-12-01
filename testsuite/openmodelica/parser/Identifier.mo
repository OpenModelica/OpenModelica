// name: Identifier
// keywords: identifier
// status: incorrect
// suite: rustOmc
//
// Using reserved words as identifiers
//

model Identifier
  Real model;
equation
  model = 2;
end Identifier;

// Result:
// Error processing file: Identifier.mo
// Failed to parse file: Identifier.mo!
//
// [openmodelica/parser/Identifier.mo:10:8-10:12:writable] Error: No viable alternative near token: model
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
// Failed to parse file: Identifier.mo!
//
// Execution failed!
// endResult
