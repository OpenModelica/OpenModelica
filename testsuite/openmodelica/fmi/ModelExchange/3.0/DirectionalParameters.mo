model DirectionalParameters
  parameter Real p = -2 annotation(Evaluate=false);
  parameter Real q = 13 annotation(Evaluate=false);
  parameter Real unused = 42 annotation(Evaluate=false);
  input Real u(start=0.5);
  output Real x(start=1, fixed=true);
  Real z(start=2, fixed=true);
  Real intermediate;
  output Real y;
equation
  intermediate = p*x + 3*z;
  der(x) = intermediate + 5*u;
  der(z) = 7*x - 11*z + q*u;
  y = 17*x + 19*z + 23*u;
end DirectionalParameters;