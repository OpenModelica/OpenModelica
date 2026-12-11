// name: RecordBinding21
// keywords:
// status: correct
//
// An inherited field of a record with a binding is evaluated.

record Base
  parameter Real c = 1;
  parameter Boolean steadyState = c < 1e-10;
end Base;

record Mat
  extends Base;
end Mat;

model Layer
  parameter Mat material;
  parameter Real cc = material.c annotation(Evaluate = true);
  Real T;
initial equation
  if not material.steadyState then
    T = 1;
  end if;
equation
  der(T) = -T;
end Layer;

model RecordBinding21
  parameter Mat mat(c = 2);
  Layer con(material = mat);
end RecordBinding21;

// Result:
// class RecordBinding21
//   parameter Real mat.c = 2.0;
//   parameter Boolean mat.steadyState = mat.c < 1e-10;
//   final parameter Real con.material.c = 2.0;
//   final parameter Boolean con.material.steadyState = false;
//   final parameter Real con.cc = 2.0;
//   Real con.T;
// initial equation
//   con.T = 1.0;
// equation
//   der(con.T) = -con.T;
// end RecordBinding21;
// endResult
