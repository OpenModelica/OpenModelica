// name:     Declaration3
// keywords: declaration
// status:   incorrect
//
// Misuse of component attributes.
//

class Declaration3
  constant parameter Real x;
end Declaration3;

// Result:
// Error processing file: Declaration3.mo
// Failed to parse file: Declaration3.mo!
//
// [openmodelica/parser/Declaration3.mo:9:3-9:11:writable] Error: No viable alternative near token: constant
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
// Failed to parse file: Declaration3.mo!
//
// Execution failed!
// endResult
