// name: ExtendsShort5
// keywords:
// status: correct
//
// Checks that the extends clauses of a class are looked up in the scope of that
// class, also when it's extended through a short class definition.
//

package P
  constant Real k = 2;
  model Base
    Real x = 0;
  end Base;
  model M
    extends Base(x = k * time);
  end M;
end P;

model Alias1 = P.M;
model Alias2 = Alias1;

model ExtendsShort5
  extends Alias2;
end ExtendsShort5;

// Result:
// class ExtendsShort5
//   Real x = 2.0 * time;
// end ExtendsShort5;
// endResult
