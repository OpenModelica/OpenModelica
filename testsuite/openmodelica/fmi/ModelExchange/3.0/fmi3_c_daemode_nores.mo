model DaeModeNoRes "the DAE of --daeMode has no residuals: there is nothing to solve for"
  output Real y;
equation
  y = 2*time + 1;
end DaeModeNoRes;
