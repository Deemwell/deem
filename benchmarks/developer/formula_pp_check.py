"""Unit check of formula_pp: hand-written formula programs must pass the hidden tests after translation.
  py -3.12 benchmarks/developer/formula_pp_check.py [-v]"""
import os, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
_argv, sys.argv = sys.argv, ["x"]
import llm_bench as lb  # noqa: E402
sys.argv = _argv
import tasks40, tasks_indep  # noqa: E402
import formula_pp  # noqa: E402

T = {t["id"]: t for t in tasks40.T + tasks_indep.T}
P = {
    "digit_sum": "Σ(d∈digits(nums[0])) d",
    "fib_n": "F(0)=0; F(1)=1; F(n)=F(n-1)+F(n-2)\nF(nums[0])",
    "perfect_numbers": "r=[n @n:2..nums[0]]|?\\n.n==Σ(d=1..<n, n%d==0) d\nlen(r)>0?r:\"none\"",
    "collatz_steps": "c(1)=0; c(n)=1+c(n%2==0?n/2:3*n+1)\nc(nums[0])",
    "is_prime": "n=nums[0]\nn≥2 ∧ #{d=2..n-1 | n mod d==0}==0 ? \"yes\" : \"no\"",
    "count_primes": "P=primes(nums[0])\n[#{p∈P},max{p | p∈P}]",
    "collatz_longest": "c(1)=0; c(n)=1+c(n%2==0?n/2:3*n+1)\nm=max{c(i) | i=1..nums[0]}\nb=min{i | i=1..nums[0], c(i)==m}\n[b,m]",
    "sum_sq_mod": "Σ(i=0..<nums[0]) i*i%7",
    "gcd_lcm": "g(a,0)=a; g(a,b)=g(b,a%b)\na,b=nums\n[g(a,b),⌊a/g(a,b)⌋*b]",
    "dot_product": "p=split(line,\"|\") a=ints(p[0]) b=ints(p[1])\nΣ(i=0..<len(a)) a[i]*b[i]",
    "prefix_sums": "[Σ(j=0..i) nums[j] @i:0..<len(nums)]",
    "attractive_numbers": "w(n)=Σ(f∈factors(n)) f[1]\n[n @n:1..nums[0]]|?\\n.isprime(w(n))",
    "count_octal": "[base(i,8) @i:0..nums[0]]",
    "matrix_chain": "d=nums\nm(i,j)=i==j ? 0 : min{m(i,k)+m(k+1,j)+d[i]*d[k+1]*d[j+1] | k=i..<j}\nm(0,len(d)-2)",
    "last_list_item": "xs=sort(nums) f(xs)=len(xs)==1?xs[0]:f(sort(xs[2:]+[xs[0]+xs[1]]))\nf(xs)",
}


def main():
    v = "-v" in sys.argv
    ok = 0
    for k, f in P.items():
        t = T[k]
        code = formula_pp.translate(f)
        d = tempfile.mkdtemp(prefix="fpp_")
        cmd, err = lb.build("deem", code, d, "human")
        if cmd is not None:
            tests = [(i + "\n", subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout) for i in t["inputs"]]
            err = lb.test_all(cmd, d, tests)
        ok += err is None
        print(("PASS" if err is None else "FAIL"), k, f"(formula {len(f)} chars -> Deem {len(code)})")
        if err is not None or v:
            print("  formula:", f.replace("\n", " / "))
            print("  deem    :", code.replace("\n", " / "))
            if err:
                print("  error  :", err[:300])
    print(f"{ok}/{len(P)} pass")


main()
