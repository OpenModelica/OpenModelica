// name: WildLexerMetaModelica
// status: incorrect
// cflags: -g=MetaModelica
// suite: rustOmc
//

class WildLexerModelica
Real _ = 1.0;
end WildLexerModelica;

// Result:
// Error processing file: WildLexerMetaModelica.mo
// Failed to parse file: WildLexerMetaModelica.mo!
//
// [openmodelica/parser/WildLexerMetaModelica.mo:8:6-8:7:writable] Error: No viable alternative near token: _
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
// Failed to parse file: WildLexerMetaModelica.mo!
//
// Execution failed!
// endResult
