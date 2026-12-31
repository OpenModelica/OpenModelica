// name: LookupLaterComponent1
// keywords: lookup record package
// status: correct
//
// Checks that the modifier of a package can use an element of a record
// component that is declared after the first use of the package.
//

record Names
  constant String names[:] = {"a", "b"};
end Names;

partial package PartialMedium
  constant String names[:];
  constant Integer n = size(names, 1);

  record State
    Real x[n];
  end State;
end PartialMedium;

package BaseMedium
  extends PartialMedium(names = fill("", 0));
end BaseMedium;

model Volume
  replaceable package Medium = BaseMedium;
  Medium.State state(x = fill(time, Medium.n));
end Volume;

model Base
  package Medium = BaseMedium(names = constants.names);
  Medium.State state(x = fill(time, Medium.n));
  constant Names constants(names = {"c"});
end Base;

model System
  Volume volume(redeclare package Medium = BaseMedium(names = constants.names));
  replaceable constant Names constants;
end System;

model LookupLaterComponent1
  extends Base;
  System system[2];
  System system3(constants(names = {"d", "e", "f"}));
end LookupLaterComponent1;

// Result:
// class LookupLaterComponent1
//   Real state.x[1];
//   constant String constants.names[1] = "c";
//   Real system[1].volume.state.x[1];
//   Real system[1].volume.state.x[2];
//   constant String system[1].constants.names[1] = "a";
//   constant String system[1].constants.names[2] = "b";
//   Real system[2].volume.state.x[1];
//   Real system[2].volume.state.x[2];
//   constant String system[2].constants.names[1] = "a";
//   constant String system[2].constants.names[2] = "b";
//   Real system3.volume.state.x[1];
//   Real system3.volume.state.x[2];
//   Real system3.volume.state.x[3];
//   constant String system3.constants.names[1] = "d";
//   constant String system3.constants.names[2] = "e";
//   constant String system3.constants.names[3] = "f";
// equation
//   state.x = {time};
//   system[1].volume.state.x = {time, time};
//   system[2].volume.state.x = {time, time};
//   system3.volume.state.x = {time, time, time};
// end LookupLaterComponent1;
// endResult
