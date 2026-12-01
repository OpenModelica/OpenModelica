// name:     ParseError2
// keywords: parse error
// status:   incorrect
// suite: rustOmc
//
// Parsing error message.
//

model ParseError2
  Real 1x;
end ParseError2;

// Result:
// Error processing file: ParseError2.mo
// Failed to parse file: ParseError2.mo!
//
// [openmodelica/parser/ParseError2.mo:10:8-10:8:writable] Error: No viable alternative near token: 1
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
// Failed to parse file: ParseError2.mo!
//
// Execution failed!
// endResult
