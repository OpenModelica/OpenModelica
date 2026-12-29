// name: ConnectInvalidType3
// keywords: connect
// status: incorrect
//
// Checks that a Real can't be connected to an Integer.
//

model ConnectInvalidType3
  connector RealInput = input Real;
  connector IntegerOutput = output Integer;

  block Source
    IntegerOutput y = 1;
  end Source;

  block Sink
    RealInput u;
  end Sink;

  Source source;
  Sink sink;
equation
  connect(source.y, sink.u);
end ConnectInvalidType3;

// Result:
// Error processing file: ConnectInvalidType3.mo
// [flattening/modelica/scodeinst/ConnectInvalidType3.mo:23:3-23:28:writable] Error: The connectors in connect(source.y, sink.u) are not type compatible: source.y has the type Integer, but sink.u has the type Real.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
